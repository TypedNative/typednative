import type { DebugSession } from "vscode";

interface Variable {
  name: string;
  value: string;
  variablesReference: number;
  presentationHint?: { lazy?: boolean };
}

/** Preview a bounded set of values from the stopped frame. No watch expressions. */
export async function inlineLocals(
  session: Pick<DebugSession, "customRequest">, frameId: number, cancelled: () => boolean,
): Promise<string> {
  const { scopes } = await session.customRequest("scopes", { frameId });
  const locals = scopes.find((s: { presentationHint?: string; name: string; expensive?: boolean }) =>
    !s.expensive && (s.presentationHint === "locals" || /^locals?$/i.test(s.name)));
  if (!locals || cancelled()) return "";
  const { variables } = await session.customRequest("variables", {
    variablesReference: locals.variablesReference, start: 0, count: 4,
  });
  const preview: string[] = [];
  for (const variable of variables.slice(0, 4) as Variable[]) {
    if (cancelled()) return "";
    if (variable.presentationHint?.lazy) continue;
    let value = variable.value;
    if (variable.variablesReference && !value.startsWith("length = ")) {
      const children: Variable[] = (await session.customRequest("variables", {
        variablesReference: variable.variablesReference, start: 0, count: 4,
      })).variables;
      const fields = children.slice(0, 3).filter(child => !child.presentationHint?.lazy);
      if (fields.length) {
        const array = fields[0].name === "[0]";
        const parts = fields.map(f => array ? f.value : f.name + ": " + f.value);
        if (children.length > 3) parts.push("…");
        value = array ? "[" + parts.join(", ") + "]" : "{" + parts.join(", ") + "}";
      }
    }
    value = value.replace(/\s+/g, " ");
    preview.push(variable.name + " = " + (value.length > 48 ? value.slice(0, 47) + "…" : value));
  }
  return preview.join("  ·  ");
}
