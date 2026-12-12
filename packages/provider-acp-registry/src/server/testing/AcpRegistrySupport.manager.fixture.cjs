const fs = require("node:fs");
const path = require("node:path");
const args = process.argv.slice(2);
const env = process.env;
const windows = env.FAKE_PLATFORM === "win32";
const manager = env.FAKE_MANAGER;
const log = manager === "npm" ? env.FAKE_NPM_LOG : env.FAKE_UV_LOG;
fs.appendFileSync(log, args.join(" ") + "\n");
const executable = (directory, name) => {
  fs.mkdirSync(directory, { recursive: true });
  const target = path.join(directory, name + (windows ? ".exe" : ""));
  fs.writeFileSync(target, "#!/bin/sh\n");
  fs.chmodSync(target, 0o755);
};
if (manager === "npm") {
  const prefix = env.npm_config_prefix || env.FAKE_NPM_PREFIX;
  const packages = path.join(prefix, ...(windows ? [] : ["lib"]), "node_modules");
  if (args[0] === "root" && args[1] === "--global") console.log(packages);
  else if (args[0] === "prefix" && args[1] === "--global") console.log(prefix);
  else if (args[0] === "install" && args[1] === "--global") {
    if (env.FAKE_NPM_INSTALL_FAILURE_LINES) {
      for (let i = 0; i < Number(env.FAKE_NPM_INSTALL_FAILURE_LINES); i++)
        process.stderr.write("npm notice resolving example dependency\n");
      process.stderr.write("npm error see the complete log for details\n");
      process.exitCode = 1;
    } else {
      const root = path.join(packages, "@example", "acp");
      fs.mkdirSync(root, { recursive: true });
      fs.writeFileSync(path.join(root, "package.json"), env.FAKE_NPM_MANIFEST);
      if (env.npm_config_bin_links !== "false")
        executable(windows ? prefix : path.join(prefix, "bin"), "example-agent");
    }
  } else process.exitCode = 64;
} else {
  const bin = env.UV_TOOL_BIN_DIR || env.FAKE_UV_BIN;
  fs.appendFileSync(
    log,
    `tool-dir=${env.UV_TOOL_DIR || ""} bin-dir=${env.UV_TOOL_BIN_DIR || ""}\n`,
  );
  if (args[0] === "tool" && args[1] === "dir" && args[2] === "--bin") console.log(bin);
  else if (args[0] === "tool" && args[1] === "list") {
    if (fs.existsSync(path.join(bin, "fast-agent" + (windows ? ".exe" : ""))))
      console.log("fast-agent-acp v0.10.1\n- fast-agent");
  } else if (args[0] === "tool" && args[1] === "install" && args[2] === "--force")
    executable(bin, "fast-agent");
  else process.exitCode = 64;
}
