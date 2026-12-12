const { spawnSync } = require("node:child_process");
const { readWorkspace } = require("./ci-changes.cjs");

function runSelected(packages, env, run) {
  const requested = new Set(env.TEST_PACKAGES?.split(" ").filter(Boolean));
  const all = requested.size === 0;
  let count = 0;
  let failed = false;
  for (const pkg of packages) {
    if (!pkg.hasTest || pkg.name === "legioncode" || pkg.name === "@legioncode/monorepo") continue;
    if (
      pkg.name === "@legioncode/web"
        ? env.INCLUDE_WEB !== "true"
        : env.INCLUDE_PACKAGES !== "true" || (!all && !requested.has(pkg.name))
    )
      continue;
    requested.delete(pkg.name);
    count++;
    if (run(pkg.dir) !== 0) failed = true;
  }
  if (!count || requested.size)
    throw new Error("Incomplete workspace test selection " + [...requested].join(", "));
  return failed ? 1 : 0;
}

if (require.main === module) {
  process.exitCode = runSelected(
    readWorkspace(),
    process.env,
    (cwd) => spawnSync("vp", ["run", "--no-cache", "test"], { cwd, stdio: "inherit" }).status,
  );
}
module.exports = { runSelected };
