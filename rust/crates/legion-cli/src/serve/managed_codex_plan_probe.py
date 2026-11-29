import sys, os, json, urllib.request, urllib.error, subprocess, threading, queue

args = sys.argv[1:]
config = {args[i + 1].split('=', 1)[0]: json.loads(args[i + 1].split('=', 1)[1])
          for i, value in enumerate(args) if value == '-c'}
url = next(value for key, value in config.items() if key.endswith('.url'))
server = next(key.split('.')[1] for key in config if key.endswith('.url'))
token = os.environ[config['mcp_servers.' + server + '.bearer_token_env_var']]
card = os.environ['PLAN_CARD']
report = {'paidModel': False}

def request(method, params, auth=True):
    headers = {'Content-Type': 'application/json', 'Accept': 'application/json, text/event-stream'}
    if auth:
        headers['Authorization'] = 'Bearer ' + token
    try:
        with urllib.request.urlopen(urllib.request.Request(url, json.dumps({
                'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': params}).encode(), headers), timeout=15) as response:
            return response.status, json.load(response)
    except urllib.error.HTTPError as error:
        return error.code, {}

def decoded(value):
    return json.loads(value['result']['content'][0]['text'])

def installed_plan_read(read_tool):
    child_env = os.environ.copy()
    for key in list(child_env):
        if key.startswith(('OPENAI_', 'CODEX_API_', 'CODEX_AUTH_', 'AZURE_OPENAI_')):
            child_env.pop(key, None)
    child = subprocess.Popen([os.environ['PLAN_CODEX_BINARY']] + args, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf-8', env=child_env)
    lines = queue.Queue()
    methods = []
    def consume():
        for line in child.stdout:
            lines.put(line)
        lines.put(None)
    threading.Thread(target=consume, daemon=True).start()
    def rpc(identity, method, params):
        methods.append(method)
        child.stdin.write(json.dumps({'id': identity, 'method': method, 'params': params}) + '\n')
        child.stdin.flush()
        while True:
            line = lines.get(timeout=25)
            if line is None:
                raise RuntimeError('Installed Codex exited before its protocol reply')
            value = json.loads(line)
            if value.get('id') == identity:
                return value
    try:
        initialized = rpc(1, 'initialize', {'clientInfo': {'name': 'native-plan-read-proof', 'version': '1'},
            'capabilities': {'experimentalApi': True}})
        report['installedInitialize'] = 'result' in initialized
        child.stdin.write('{"method":"initialized"}\n')
        child.stdin.flush()
        started = rpc(2, 'thread/start', {'cwd': os.environ['PLAN_ROOT'], 'approvalPolicy': 'on-request',
            'sandbox': 'read-only', 'ephemeral': True})
        if 'error' in started:
            raise RuntimeError('Installed Codex refused the isolated no-model thread')
        thread = started['result']['thread']['id']
        status = rpc(3, 'mcpServerStatus/list', {'threadId': thread, 'serverName': server, 'detail': 'toolsAndAuthOnly'})
        entry = status['result']['data'][0]
        report['installedConnected'] = entry['runtimeStatus'] == 'connected' and entry['authStatus'] == 'bearerToken'
        tools = entry['tools']
        if isinstance(tools, dict):
            tools = [dict(tool, name=name) for name, tool in tools.items()]
        proposal = next(tool for tool in tools if tool['name'].endswith('workflow_board_propose'))
        report['installedPlanOnlySchema'] = proposal['inputSchema']['properties']['stage']['enum'] == ['plan'] and proposal['inputSchema']['properties']['kind']['enum'] == ['plan']
        result = rpc(4, 'mcpServer/tool/call', {'threadId': thread, 'server': server,
            'tool': read_tool, 'arguments': {'cardId': card}})
        body = result['result']['structuredContent']
        report['installedBoundPlanRead'] = body['cardId'] == card and body['stage'] == 'plan' and body['allowedProposalKinds'] == ['plan']
        report['installedNoModelTurn'] = methods == ['initialize', 'thread/start', 'mcpServerStatus/list', 'mcpServer/tool/call']
    finally:
        child.kill()
        child.wait(timeout=10)

try:
    status, listing = request('tools/list', {})
    assert status == 200
    proposal = next(tool for tool in listing['result']['tools'] if tool['name'].endswith('workflow_board_propose'))
    read = next(tool['name'] for tool in listing['result']['tools'] if tool['name'].endswith('workflow_board_read_brief'))
    schema = proposal['inputSchema']
    report['planOnlySchema'] = schema['properties']['stage']['enum'] == ['plan'] and schema['properties']['kind']['enum'] == ['plan'] and 'tasks' in schema['properties'] and 'acceptanceCriteria' not in schema['properties']
    report['missingBearerDenied'] = request('tools/list', {}, False)[0] == 401
    _, response = request('tools/call', {'name': read, 'arguments': {'cardId': card}})
    brief = decoded(response)
    revision = brief['revision']
    report['boundPlanScope'] = brief['stage'] == 'plan' and brief['allowedProposalKinds'] == ['plan'] and not brief['proposalRequiresDelegation']
    report['briefExplainsRoute'] = all(text in brief['briefMarkdown'] for text in ['allowedProposalKinds', 'separately identified CLI-owned workflow', 'fresh turn'])
    base = {'cardId': card, 'stage': 'plan', 'kind': 'plan', 'expectedRevision': revision}
    def propose(value):
        return request('tools/call', {'name': proposal['name'], 'arguments': value})[1]
    def denied(value):
        return propose(value)['result'].get('isError') is True
    task = {'taskId': 'native-task', 'title': 'Reviewable task contract', 'filesAllowed': ['src/output.txt'], 'testingMethod': 'existing-checks'}
    report['wrongStageDenied'] = denied(dict(base, stage='spec', kind='spec', brief='Not authorized'))
    report['foreignCardDenied'] = denied(dict(base, cardId='foreign', tasks=[task]))
    report['missingRevisionDenied'] = denied({'cardId': card, 'stage': 'plan', 'kind': 'plan', 'tasks': [task]})
    report['taskStatusDenied'] = denied(dict(base, tasks=[dict(task, status='completed')]))
    report['humanApprovalDenied'] = denied(dict(base, approved=True, tasks=[task]))
    report['nestedPlanDenied'] = denied(dict(base, plan={'tasks': [task]}))
    if os.environ.get('PLAN_CODEX_BINARY'):
        installed_plan_read(read)
    else:
        result = propose(dict(base, tasks=[task], acMappings=[{'criterionId': 'AC-01', 'method': 'manual', 'procedure': 'Inspect current output'}]))
        report['draftSaved'] = not result['result'].get('isError', False)
        if not report['draftSaved']:
            raise ValueError(result['result']['content'][0]['text'])
        updated = decoded(result)
        report['staleRevisionDenied'] = denied(dict(base, tasks=[task]))
        report['revisionAdvanced'] = updated['revision'] > revision
    with urllib.request.urlopen(os.environ['PLAN_REVOKE_URL'], timeout=15) as response:
        assert response.status == 200
    report['revokedParentDenied'] = request('tools/list', {})[0] == 401
except Exception as error:
    report['failure'] = str(error).replace(token, '[redacted]')
with open(os.environ['PLAN_REPORT'], 'w', encoding='utf-8') as output:
    json.dump(report, output)
for line in sys.stdin:
    value = json.loads(line)
    method, identity = value.get('method'), value.get('id')
    if method == 'initialize':
        reply = {'id': identity, 'result': {'userAgent': 'native-plan-proof'}}
    elif method == 'thread/start':
        reply = {'id': identity, 'result': {'thread': {'id': 'native-plan-shim'}}}
    elif method == 'turn/start':
        print(json.dumps({'method': 'turn/completed', 'params': {'turn': {'id': 'turn', 'status': 'completed'}}}), flush=True)
        break
    else:
        continue
    print(json.dumps(reply), flush=True)
