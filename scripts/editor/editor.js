// The code editor on /bots: CodeMirror with Python, in the site's colours. build.sh bundles it.
import { basicSetup, EditorView } from "codemirror";
import { indentWithTab } from "@codemirror/commands";
import { python } from "@codemirror/lang-python";
import { HighlightStyle, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { setDiagnostics } from "@codemirror/lint";
import { Prec } from "@codemirror/state";
import { keymap } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

const colours = HighlightStyle.define([
  { tag: [t.keyword, t.operatorKeyword, t.controlKeyword, t.definitionKeyword], color: "#ffc24a" },
  { tag: [t.string, t.special(t.string)], color: "#a9d6a0" },
  { tag: [t.number, t.bool, t.null], color: "#ff9d7a" },
  { tag: t.comment, color: "#a3b0b7", fontStyle: "italic" },
  { tag: [t.function(t.variableName), t.function(t.definition(t.variableName))], color: "#9cc4f5" },
]);

const look = EditorView.theme({
  "&": { height: "100%", backgroundColor: "#29343c", color: "#f3ede0", fontSize: "14.5px" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "var(--mono)", lineHeight: "1.55" },
  ".cm-content": { caretColor: "#ffc24a", padding: "12px 0" },
  ".cm-cursor": { borderLeftColor: "#ffc24a", borderLeftWidth: "2px" },
  ".cm-gutters": { backgroundColor: "#29343c", color: "#93a2aa", border: "0" },
  ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "#ffffff0d" },
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "#4f6675" },
  ".cm-selectionMatch": { backgroundColor: "#ffc24a33" },
  "&.cm-focused .cm-matchingBracket": { backgroundColor: "#ffc24a44" },
  ".cm-foldPlaceholder": { backgroundColor: "#46565f", border: "0", color: "#f3ede0" },
  ".cm-panels, .cm-tooltip": { backgroundColor: "#1d252b", color: "#f3ede0", border: "0" },
  ".cm-lintRange-error": { backgroundImage: "none", backgroundColor: "#c93a2b88" },
}, { dark: true });

/** `run` is for Ctrl or Cmd with Enter. */
export function editor(parent, { changed, run }) {
  const view = new EditorView({
    parent,
    extensions: [
      Prec.highest(keymap.of([{ key: "Mod-Enter", run: () => (run(), true) }])),
      basicSetup, keymap.of([indentWithTab]), indentUnit.of("    "),
      python(), syntaxHighlighting(colours), look,
      EditorView.contentAttributes.of({ "aria-label": "Your bot's Python code" }),
      EditorView.updateListener.of((u) => u.docChanged && changed()),
    ],
  });
  return {
    get text() { return view.state.doc.toString(); },
    /** Undo brings the old code back. */
    set text(insert) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert }, selection: { anchor: 0 }, scrollIntoView: true });
    },
    /** Marks a line and scrolls to it. No line clears the mark. */
    mark(line, message) {
      const at = line >= 1 && line <= view.state.doc.lines ? view.state.doc.line(line) : null;
      const from = at && at.from + at.text.search(/\S|$/);
      view.dispatch(setDiagnostics(view.state, at ? [{ from, to: at.to, severity: "error", message }] : []));
      if (at) view.dispatch({ effects: EditorView.scrollIntoView(from, { y: "center" }) });
    },
  };
}
