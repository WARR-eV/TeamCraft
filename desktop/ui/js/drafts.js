// SPDX-License-Identifier: MPL-2.0
// TeamCraft Desktop – text typed into a tab and not sent yet. A tab is drawn
// again when one comes back to it, after an action in it and after a live
// update; what was typed is kept with the tab until it is sent or the tab is
// closed. No imports: scripts/desktop-drafts.test.mjs tests it with plain
// Node.js. Used by change.js and requests.js.

function draftKey(user, name) { return user + " " + name; }

/** Fills `field` with what `user` typed into it when the tab was drawn
 *  before, and remembers what is typed now. Returns the field. */
export function keepDraft(tab, user, name, field) {
  var drafts = tab.drafts || (tab.drafts = {}), key = draftKey(user, name);
  if (drafts[key]) field.value = drafts[key];
  field.addEventListener("input", function () { drafts[key] = field.value; });
  return field;
}

/** Forgets the text of the fields `names`: it was sent. */
export function dropDrafts(tab, user, names) {
  names.forEach(function (name) { if (tab.drafts) delete tab.drafts[draftKey(user, name)]; });
}
