// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – what closes a dialog with typed text in it (#689). No
// imports and no DOM: scripts/desktop-dialog-rules.test.mjs tests it with
// plain Node.js. Used by dialog() in core.js.

/** Does a change of this field count as something the user typed or chose?
 * Not a search or filter field, and not a field whose change is saved at once
 * (`data-applied`). `field`: {tagName, type, hasAttribute(name)}. */
export function countsAsTyped(field) {
  if (!field || !/^(INPUT|TEXTAREA|SELECT)$/.test(field.tagName)) return false;
  return field.type !== "search" && !field.hasAttribute("data-applied");
}

/**
 * What a click beside the dialog (`how` "backdrop") or `Esc` ("escape") does:
 * "close" while nothing was changed; with changed fields a click does nothing
 * ("stay") and `Esc` asks first ("ask").
 */
export function dismissStep(how, changed) {
  if (!changed) return "close";
  return how === "escape" ? "ask" : "stay";
}
