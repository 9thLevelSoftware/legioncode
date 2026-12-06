import {
  HermesYamlNodeKind,
  type HermesYamlImportInput,
  type HermesYamlImportResult,
  type HermesYamlNodeSummary,
  WorkbenchRequestError,
  isValidWorkbenchRelativePath,
} from "@legioncode/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";

const decodeNodeKindOption = Schema.decodeUnknownOption(HermesYamlNodeKind);
const decodeJsonUnknownOption = Schema.decodeUnknownOption(Schema.fromJsonString(Schema.Unknown));
const isWorkbenchRequestError = Schema.is(WorkbenchRequestError);

function unquoteYamlScalar(raw: string): string {
  const trimmed = raw.trim();
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"')) ||
    (trimmed.startsWith("'") && trimmed.endsWith("'"))
  ) {
    return trimmed.slice(1, -1).trim();
  }
  return trimmed;
}

function stripInlineComment(line: string): string {
  let inSingle = false;
  let inDouble = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (ch === "'" && !inDouble) inSingle = !inSingle;
    else if (ch === '"' && !inSingle) inDouble = !inDouble;
    else if (ch === "#" && !inSingle && !inDouble && (i === 0 || /\s/u.test(line[i - 1]!))) {
      return line.slice(0, i).trimEnd();
    }
  }
  return line.trimEnd();
}

function normalizeNodeKind(rawKind: string): {
  readonly kind: HermesYamlNodeKind;
  readonly warning?: string;
} | null {
  const normalized = rawKind.trim().toLowerCase();
  if (normalized === "send_message") {
    return {
      kind: "pass",
      warning: "Mapped Hermes 'send_message' node onto 'pass' notification step.",
    };
  }
  const decoded = decodeNodeKindOption(normalized);
  return Option.isSome(decoded) ? { kind: decoded.value } : null;
}

interface ParsedHermesDoc {
  readonly workflowName: string;
  readonly version: number;
  readonly triggers: ReadonlyArray<string>;
  readonly nodes: ReadonlyArray<HermesYamlNodeSummary>;
  readonly warnings: ReadonlyArray<string>;
}

function parseFromJsonObject(
  obj: Record<string, unknown>,
): ParsedHermesDoc | WorkbenchRequestError {
  const rawName =
    (typeof obj.name === "string" ? obj.name : undefined) ??
    (typeof obj.id === "string" ? obj.id : undefined) ??
    "";
  const workflowName = rawName.trim();
  if (workflowName === "") {
    return new WorkbenchRequestError({
      code: "yaml_parse_error",
      message: "Hermes workflow YAML must declare a non-empty 'name' or 'id'.",
    });
  }
  const rawVersion = typeof obj.version === "number" ? Math.trunc(obj.version) : 1;
  const version = rawVersion >= 1 ? rawVersion : 1;
  const warnings: string[] = [];

  const triggers: string[] = [];
  if (Array.isArray(obj.triggers)) {
    for (const trig of obj.triggers) {
      if (typeof trig === "string" && trig.trim() !== "") {
        triggers.push(trig.trim());
      } else if (typeof trig === "object" && trig !== null && "type" in trig) {
        const t = String((trig as { type?: unknown }).type ?? "").trim();
        if (t !== "") triggers.push(t);
      }
    }
  }

  const nodes: HermesYamlNodeSummary[] = [];
  const rawNodes = obj.nodes;
  if (Array.isArray(rawNodes)) {
    for (const item of rawNodes) {
      if (typeof item !== "object" || item === null) continue;
      const rec = item as Record<string, unknown>;
      const nodeId = String(rec.id ?? rec.nodeId ?? "").trim();
      const rawKind = String(rec.kind ?? rec.type ?? "pass").trim();
      if (nodeId === "") {
        return new WorkbenchRequestError({
          code: "yaml_parse_error",
          message: "Every Hermes list node must specify a non-empty 'id'.",
        });
      }
      const mapped = normalizeNodeKind(rawKind);
      if (mapped === null) {
        return new WorkbenchRequestError({
          code: "yaml_parse_error",
          message: `Unsupported Hermes node kind '${rawKind}' on node '${nodeId}'.`,
        });
      }
      if (mapped.warning) warnings.push(mapped.warning);
      const goalMode = rec.goal_mode === true || rec.goalMode === true;
      const rawMax = rec.goal_max_turns ?? rec.goalMaxTurns;
      const goalMaxTurns =
        typeof rawMax === "number" && Number.isInteger(rawMax) && rawMax >= 1 ? rawMax : null;
      nodes.push({ nodeId, kind: mapped.kind, goalMode, goalMaxTurns });
    }
  } else if (typeof rawNodes === "object" && rawNodes !== null) {
    for (const [key, val] of Object.entries(rawNodes as Record<string, unknown>)) {
      const nodeId = key.trim();
      if (nodeId === "" || typeof val !== "object" || val === null) continue;
      const rec = val as Record<string, unknown>;
      const rawKind = String(rec.kind ?? rec.type ?? "pass").trim();
      const mapped = normalizeNodeKind(rawKind);
      if (mapped === null) {
        return new WorkbenchRequestError({
          code: "yaml_parse_error",
          message: `Unsupported Hermes node kind '${rawKind}' on node '${nodeId}'.`,
        });
      }
      if (mapped.warning) warnings.push(mapped.warning);
      const goalMode = rec.goal_mode === true || rec.goalMode === true;
      const rawMax = rec.goal_max_turns ?? rec.goalMaxTurns;
      const goalMaxTurns =
        typeof rawMax === "number" && Number.isInteger(rawMax) && rawMax >= 1 ? rawMax : null;
      nodes.push({ nodeId, kind: mapped.kind, goalMode, goalMaxTurns });
    }
  }

  if (nodes.length === 0) {
    return new WorkbenchRequestError({
      code: "yaml_parse_error",
      message: "Hermes workflow YAML must declare at least one node under 'nodes'.",
    });
  }

  return { workflowName, version, triggers, nodes, warnings };
}

interface RawNodeDraft {
  nodeId: string;
  rawKind: string;
  goalMode: boolean;
  goalMaxTurns: number | null;
}

function parseIndentedHermesYaml(yamlSource: string): ParsedHermesDoc | WorkbenchRequestError {
  const trimmedSource = yamlSource.trim();
  if (trimmedSource === "" || trimmedSource.includes("\t")) {
    return new WorkbenchRequestError({
      code: "yaml_parse_error",
      message:
        trimmedSource === ""
          ? "Hermes YAML source cannot be empty."
          : "Invalid YAML indentation: tab characters are not permitted.",
    });
  }

  if (trimmedSource.startsWith("{") || trimmedSource.startsWith("[")) {
    const jsonParsed = decodeJsonUnknownOption(trimmedSource);
    if (
      Option.isNone(jsonParsed) ||
      typeof jsonParsed.value !== "object" ||
      jsonParsed.value === null ||
      Array.isArray(jsonParsed.value)
    ) {
      return new WorkbenchRequestError({
        code: "yaml_parse_error",
        message: "Malformed JSON-formatted Hermes workflow document.",
      });
    }
    return parseFromJsonObject(jsonParsed.value as Record<string, unknown>);
  }

  let workflowId = "";
  let workflowName = "";
  let version = 1;
  const triggers: string[] = [];
  const drafts: RawNodeDraft[] = [];
  const warnings: string[] = [];

  type Section = "root" | "triggers" | "nodes" | "other";
  let section: Section = "root";
  let currentDraft: RawNodeDraft | null = null;
  let sawTopLevelKey = false;

  const lines = yamlSource.split(/\r?\n/u);
  for (let idx = 0; idx < lines.length; idx += 1) {
    const cleaned = stripInlineComment(lines[idx]!);
    if (cleaned.trim() === "" || cleaned.trim() === "---") continue;

    const indent = cleaned.length - cleaned.trimStart().length;
    const content = cleaned.trim();

    if (indent === 0) {
      currentDraft = null;
      const colonIdx = content.indexOf(":");
      if (colonIdx <= 0) {
        return new WorkbenchRequestError({
          code: "yaml_parse_error",
          message: `Invalid YAML syntax at line ${idx + 1}: expected 'key: value'.`,
        });
      }
      sawTopLevelKey = true;
      const key = content.slice(0, colonIdx).trim();
      const rest = content.slice(colonIdx + 1).trim();

      if (key === "id") {
        workflowId = unquoteYamlScalar(rest);
        section = "root";
      } else if (key === "name") {
        workflowName = unquoteYamlScalar(rest);
        section = "root";
      } else if (key === "version") {
        const parsedVer = Number.parseInt(unquoteYamlScalar(rest), 10);
        if (!Number.isFinite(parsedVer) || parsedVer < 1) {
          return new WorkbenchRequestError({
            code: "yaml_parse_error",
            message: `Invalid workflow version '${rest}' at line ${idx + 1}.`,
          });
        }
        version = parsedVer;
        section = "root";
      } else if (key === "triggers") {
        section = "triggers";
        if (rest.startsWith("[") && rest.endsWith("]")) {
          const items = rest
            .slice(1, -1)
            .split(",")
            .map((item) => unquoteYamlScalar(item))
            .filter(Boolean);
          triggers.push(...items);
        }
      } else if (key === "nodes") {
        section = "nodes";
      } else {
        section = "other";
      }
      continue;
    }

    if (section === "triggers") {
      if (content.startsWith("-")) {
        const item = content.slice(1).trim();
        if (item.includes(":")) {
          const [k, v] = item.split(":", 2);
          if ((k?.trim() === "type" || k?.trim() === "kind") && v) {
            const trigName = unquoteYamlScalar(v);
            if (trigName !== "") triggers.push(trigName);
          }
        } else {
          const trigName = unquoteYamlScalar(item);
          if (trigName !== "") triggers.push(trigName);
        }
      } else if (content.startsWith("type:") || content.startsWith("kind:")) {
        const trigName = unquoteYamlScalar(content.slice(content.indexOf(":") + 1));
        if (trigName !== "" && !triggers.includes(trigName)) triggers.push(trigName);
      }
      continue;
    }

    if (section === "nodes") {
      if (content.startsWith("-")) {
        const afterDash = content.slice(1).trim();
        currentDraft = {
          nodeId: "",
          rawKind: "pass",
          goalMode: false,
          goalMaxTurns: null,
        };
        drafts.push(currentDraft);
        if (afterDash.includes(":")) {
          const colon = afterDash.indexOf(":");
          const k = afterDash.slice(0, colon).trim();
          const v = unquoteYamlScalar(afterDash.slice(colon + 1));
          if (k === "id" || k === "nodeId") currentDraft.nodeId = v;
          else if (k === "type" || k === "kind") currentDraft.rawKind = v;
        }
        continue;
      }

      const colonIdx = content.indexOf(":");
      if (colonIdx <= 0) continue;
      const key = content.slice(0, colonIdx).trim();
      const rawVal = content.slice(colonIdx + 1).trim();

      // Map-style node header (`  plan:` at indent 2 with empty scalar)
      if (indent <= 2 && rawVal === "") {
        currentDraft = {
          nodeId: unquoteYamlScalar(key),
          rawKind: "pass",
          goalMode: false,
          goalMaxTurns: null,
        };
        drafts.push(currentDraft);
        continue;
      }

      if (currentDraft !== null) {
        const scalar = unquoteYamlScalar(rawVal);
        if (key === "id" || key === "nodeId") {
          currentDraft.nodeId = scalar;
        } else if (key === "type" || key === "kind") {
          currentDraft.rawKind = scalar;
        } else if (key === "goal_mode" || key === "goalMode") {
          currentDraft.goalMode = scalar.toLowerCase() === "true";
        } else if (key === "goal_max_turns" || key === "goalMaxTurns") {
          const parsedTurns = Number.parseInt(scalar, 10);
          if (!Number.isFinite(parsedTurns) || parsedTurns < 1) {
            return new WorkbenchRequestError({
              code: "yaml_parse_error",
              message: `goal_max_turns on node '${currentDraft.nodeId || "<unnamed>"}' must be a positive integer.`,
            });
          }
          currentDraft.goalMaxTurns = parsedTurns;
        }
      }
    }
  }

  if (!sawTopLevelKey) {
    return new WorkbenchRequestError({
      code: "yaml_parse_error",
      message: "Hermes YAML source did not contain valid top-level keys.",
    });
  }

  const resolvedName = (workflowName || workflowId).trim();
  if (resolvedName === "") {
    return new WorkbenchRequestError({
      code: "yaml_parse_error",
      message: "Hermes workflow YAML must declare a non-empty 'name' or 'id'.",
    });
  }

  if (drafts.length === 0) {
    return new WorkbenchRequestError({
      code: "yaml_parse_error",
      message: "Hermes workflow YAML must declare at least one node under 'nodes'.",
    });
  }

  const seenNodeIds = new Set<string>();
  const nodes: HermesYamlNodeSummary[] = [];
  for (const draft of drafts) {
    const id = draft.nodeId.trim();
    if (id === "") {
      return new WorkbenchRequestError({
        code: "yaml_parse_error",
        message: "Every Hermes workflow node must have a non-empty identifier.",
      });
    }
    if (seenNodeIds.has(id)) {
      return new WorkbenchRequestError({
        code: "yaml_parse_error",
        message: `Duplicate Hermes node id '${id}'.`,
      });
    }
    seenNodeIds.add(id);

    const mapped = normalizeNodeKind(draft.rawKind);
    if (mapped === null) {
      return new WorkbenchRequestError({
        code: "yaml_parse_error",
        message: `Unsupported Hermes node kind '${draft.rawKind}' on node '${id}'.`,
      });
    }
    if (mapped.warning) warnings.push(mapped.warning);
    nodes.push({
      nodeId: id,
      kind: mapped.kind,
      goalMode: draft.goalMode,
      goalMaxTurns: draft.goalMaxTurns,
    });
  }

  if (yamlSource.includes("${")) {
    const unclosed = [...yamlSource.matchAll(/\$\{[^}\n]*$/gmu)];
    if (unclosed.length > 0) {
      return new WorkbenchRequestError({
        code: "yaml_parse_error",
        message: "Unclosed '${...}' template expression in Hermes YAML.",
      });
    }
  }

  return {
    workflowName: resolvedName,
    version,
    triggers,
    nodes,
    warnings,
  };
}

export const compileHermesYaml = Effect.fn("HermesYamlCompiler.compileHermesYaml")(function* (
  input: HermesYamlImportInput,
): Effect.fn.Return<Omit<HermesYamlImportResult, "saved">, WorkbenchRequestError> {
  if (!isValidWorkbenchRelativePath(input.fileName)) {
    return yield* new WorkbenchRequestError({
      code: "invalid_input",
      message: `Workflow file name '${input.fileName}' must be a safe relative path.`,
    });
  }
  const parsed = parseIndentedHermesYaml(input.yamlSource);
  if (isWorkbenchRequestError(parsed)) {
    return yield* parsed;
  }
  return {
    projectId: input.projectId,
    fileName: input.fileName,
    workflowName: parsed.workflowName,
    version: parsed.version,
    triggers: parsed.triggers,
    nodes: parsed.nodes,
    warnings: parsed.warnings,
  };
});
