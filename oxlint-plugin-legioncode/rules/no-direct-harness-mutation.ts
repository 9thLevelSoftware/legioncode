import { defineRule, type ESTree } from "@oxlint/plugins";
import * as Option from "effect/Option";

import { getPropertyName, unwrapExpression } from "../utils.ts";

const WRITE_FIRST_ARG_METHODS = new Set([
  "writeFile",
  "writeFileSync",
  "writeFileString",
  "appendFile",
  "appendFileSync",
  "rm",
  "rmSync",
  "unlink",
  "unlinkSync",
  "truncate",
  "truncateSync",
]);

const WRITE_SECOND_ARG_METHODS = new Set(["rename", "renameSync", "copyFile", "copyFileSync"]);

const PATH_JOIN_METHODS = new Set(["join", "resolve"]);

const readOptions = (options: ReadonlyArray<unknown>) => {
  const [first] = options;
  return {
    allowSanctionedBridge:
      typeof first === "object" &&
      first !== null &&
      "allowSanctionedBridge" in first &&
      first.allowSanctionedBridge === true,
    enforceInTests:
      typeof first === "object" &&
      first !== null &&
      "enforceInTests" in first &&
      first.enforceInTests === true,
  };
};

const isTestOrSanctionedFile = (
  filename: string,
  allowSanctionedBridge: boolean,
  enforceInTests: boolean,
): boolean => {
  const normalized = filename.replaceAll("\\", "/");
  if (allowSanctionedBridge || normalized.endsWith("/policy/AegisBridgeService.ts")) {
    return true;
  }
  if (!enforceInTests && /\.(?:test|spec|testkit)\.[cm]?[jt]sx?$/iu.test(normalized)) {
    return true;
  }
  return false;
};

const stringReferencesHarness = (raw: string): boolean => {
  const normalized = raw.replaceAll("\\", "/");
  return (
    normalized === ".harness" ||
    normalized.startsWith(".harness/") ||
    normalized.includes("/.harness/") ||
    normalized.endsWith("/.harness")
  );
};

const expressionReferencesHarness = (node: unknown): boolean => {
  const unwrapped = unwrapExpression(node);
  if (Option.isNone(unwrapped)) return false;
  const expr = unwrapped.value;

  if (expr.type === "Literal" && typeof expr.value === "string") {
    return stringReferencesHarness(expr.value);
  }

  if (expr.type === "TemplateLiteral") {
    const joined = expr.quasis.map((q) => q.value.cooked ?? q.value.raw).join("*");
    return stringReferencesHarness(joined);
  }

  if (expr.type === "BinaryExpression" && expr.operator === "+") {
    return expressionReferencesHarness(expr.left) || expressionReferencesHarness(expr.right);
  }

  if (expr.type === "CallExpression") {
    const callee = unwrapExpression(expr.callee);
    if (Option.isSome(callee) && callee.value.type === "MemberExpression") {
      const prop = Option.getOrNull(getPropertyName(callee.value.property));
      if (prop !== null && PATH_JOIN_METHODS.has(prop)) {
        return expr.arguments.some((arg) => expressionReferencesHarness(arg));
      }
    }
  }

  return false;
};

const DIAGNOSTIC_MESSAGE =
  "Direct mutation of '.harness/' files is forbidden outside sanctioned human policy bridges. Do instead: Route human-approved .harness/policy.json updates through AegisBridgeService.updatePolicyOverrides, or submit agent-discovered rules and fixtures via workbench.proposeLesson.";

export default defineRule({
  meta: {
    type: "problem",
    docs: {
      description:
        "Forbid direct filesystem writes or deletes under .harness/ outside sanctioned human-approved bridge modules.",
    },
    schema: [
      {
        type: "object",
        properties: {
          allowSanctionedBridge: {
            type: "boolean",
            description: "Allow sanctioned .harness/policy.json writes in the human bridge.",
          },
          enforceInTests: {
            type: "boolean",
            description: "Also enforce on *.test.ts fixtures.",
          },
        },
        additionalProperties: false,
      },
    ],
    defaultOptions: [{ allowSanctionedBridge: false, enforceInTests: false }],
  },
  create(context) {
    const { allowSanctionedBridge, enforceInTests } = readOptions(context.options);
    if (isTestOrSanctionedFile(context.filename, allowSanctionedBridge, enforceInTests)) {
      return {};
    }

    return {
      CallExpression(node: ESTree.CallExpression) {
        const callee = unwrapExpression(node.callee);
        if (Option.isNone(callee)) return;

        const methodName =
          callee.value.type === "Identifier"
            ? callee.value.name
            : callee.value.type === "MemberExpression"
              ? Option.getOrNull(getPropertyName(callee.value.property))
              : null;
        if (methodName === null) return;

        const targetArg = WRITE_FIRST_ARG_METHODS.has(methodName)
          ? node.arguments[0]
          : WRITE_SECOND_ARG_METHODS.has(methodName)
            ? node.arguments[1]
            : undefined;
        if (targetArg === undefined) return;

        if (expressionReferencesHarness(targetArg)) {
          context.report({
            node: targetArg,
            message: DIAGNOSTIC_MESSAGE,
          });
        }
      },
    };
  },
});
