import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";

const ownershipFile = ".legioncode-dist-files.json";
const checksumFile = "SHA256SUMS.txt";
const hash = (file) => crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex");

function relativeFile(root, relative) {
  if (relative.includes("\\") || relative.includes(":") || relative.includes("\0") || path.isAbsolute(relative) || relative.split("/").some((part) => !part || part === "." || part === "..")) {
    throw new Error("Invalid distribution inventory path");
  }
  const resolved = path.resolve(root, ...relative.split("/"));
  if (!resolved.startsWith(`${root}${path.sep}`)) throw new Error("Distribution path escapes its output");
  let current = root;
  for (const segment of relative.split("/")) {
    current = path.join(current, segment);
    if (fs.existsSync(current) && fs.lstatSync(current).isSymbolicLink()) throw new Error("Distribution output contains a symbolic link");
  }
  return resolved;
}

function inventory(output) {
  const marker = path.join(output, ownershipFile);
  if (fs.existsSync(marker)) {
    const previous = JSON.parse(fs.readFileSync(relativeFile(output, ownershipFile), "utf8"));
    if (previous.kind !== "legioncode-distribution" || previous.version !== 1 || !previous.files || typeof previous.files !== "object" || Array.isArray(previous.files)) throw new Error("Unrecognized distribution ownership inventory");
    return new Map(Object.entries(previous.files));
  }
  const manifest = path.join(output, checksumFile);
  if (!fs.existsSync(manifest)) return new Map();
  const lines = fs.readFileSync(relativeFile(output, checksumFile), "utf8").trim().split(/\r?\n/u).filter(Boolean);
  return new Map(lines.map((line) => {
    const match = /^([a-f0-9]{64})  (.+)$/u.exec(line);
    if (!match) throw new Error("Existing checksum file is not a LegionCode artifact manifest");
    return [match[2], match[1]];
  }));
}

function files(root, prefix = "") {
  return fs.readdirSync(root, { withFileTypes: true }).flatMap((entry) => {
    if (entry.isSymbolicLink()) throw new Error("Staged distribution contains a symbolic link");
    const name = prefix ? `${prefix}/${entry.name}` : entry.name;
    return entry.isDirectory() ? files(path.join(root, entry.name), name) : [name];
  });
}

export function createDistributionStage(destination, repository) {
  const output = path.resolve(destination);
  const relative = path.relative(output, path.resolve(repository));
  if (output === path.parse(output).root || relative === "" || relative !== ".." && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative)) throw new Error("Distribution output must not contain the repository or be a filesystem root");
  if (fs.existsSync(output) && (!fs.lstatSync(output).isDirectory() || fs.lstatSync(output).isSymbolicLink())) throw new Error("Distribution output must be an ordinary directory");
  fs.mkdirSync(path.dirname(output), { recursive: true });
  const staging = fs.mkdtempSync(path.join(path.dirname(output), `.${path.basename(output)}.staging-`));
  return {
    directory: staging,
    publish() {
      const previous = inventory(output);
      for (const [name, digest] of previous) {
        relativeFile(output, name);
        if (!/^[a-f0-9]{64}$/u.test(digest) || name === ownershipFile || name === checksumFile) throw new Error("Invalid owned artifact entry");
      }
      const current = new Map(files(staging).filter((name) => name !== checksumFile).map((name) => [name, hash(relativeFile(staging, name))]));
      const rebuilt = new Set(Array.from(current.keys(), (name) => name.split("/")[0]));
      const obsolete = Array.from(previous.keys()).filter((name) => rebuilt.has(name.split("/")[0]) && !current.has(name));
      const replacements = [...current.keys(), checksumFile];
      for (const name of [...replacements, ...obsolete]) {
        const target = relativeFile(output, name);
        if (!fs.existsSync(target)) continue;
        if (!fs.lstatSync(target).isFile()) throw new Error(`Distribution target is not a file: ${name}`);
        if (name !== checksumFile && (!previous.has(name) || hash(target) !== previous.get(name))) throw new Error(`Distribution target has unowned or modified content: ${name}`);
      }
      const owned = new Map(previous);
      for (const name of obsolete) owned.delete(name);
      for (const [name, digest] of current) owned.set(name, digest);
      fs.writeFileSync(path.join(staging, ownershipFile), JSON.stringify({ kind: "legioncode-distribution", version: 1, files: Object.fromEntries(owned) }) + "\n");
      const backup = `${staging}.previous`;
      const moved = [];
      const installed = [];
      let published = false;
      fs.mkdirSync(output, { recursive: true });
      try {
        for (const name of [...new Set([...replacements, ...obsolete, ownershipFile])]) {
          const target = relativeFile(output, name);
          if (fs.existsSync(target)) {
            const saved = relativeFile(backup, name);
            fs.mkdirSync(path.dirname(saved), { recursive: true });
            fs.renameSync(target, saved);
            moved.push(name);
          }
        }
        for (const name of [...replacements, ownershipFile]) {
          const source = relativeFile(staging, name);
          if (!fs.existsSync(source)) continue;
          const target = relativeFile(output, name);
          fs.mkdirSync(path.dirname(target), { recursive: true });
          fs.renameSync(source, target);
          installed.push(name);
        }
        published = true;
      } catch (error) {
        for (const name of installed.reverse()) fs.rmSync(relativeFile(output, name));
        for (const name of moved.reverse()) {
          const target = relativeFile(output, name);
          fs.mkdirSync(path.dirname(target), { recursive: true });
          fs.renameSync(relativeFile(backup, name), target);
        }
        throw error;
      } finally {
        if (published && fs.existsSync(backup)) fs.rmSync(backup, { recursive: true, force: true });
      }
    },
    dispose() {
      fs.rmSync(staging, { recursive: true, force: true });
    },
  };
}
