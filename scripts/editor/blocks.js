// The block editor on /bots. build.sh bundles it with Blockly.
import * as Blockly from "blockly";
import { blocksIn, STARTER, theme, TOOLBOX, toPython } from "./blocks-to-python.js";

export { blocksIn, STARTER };

export function blockEditor(parent, { changed }) {
  const workspace = Blockly.inject(parent, {
    toolbox: TOOLBOX, theme, renderer: "zelos", media: "/bots/media/", sounds: false, trashcan: false,
    zoom: { controls: true, wheel: false, pinch: true, startScale: 0.75, minScale: 0.4, maxScale: 1.6 },
    move: { scrollbars: true, drag: true, wheel: true },
    grid: { spacing: 32, length: 2, colour: "#c3cccc", snap: false },
  });
  // Loose blocks are drawn faded, because they don't run.
  workspace.addChangeListener(Blockly.Events.disableOrphans);
  workspace.addChangeListener((e) => !e.isUiEvent && changed());
  new ResizeObserver(() => Blockly.svgResize(workspace)).observe(parent);
  return {
    get python() { return toPython(workspace); },
    get plainPython() { return toPython(workspace, { keepBlocks: false }); },
    get blocks() { return Blockly.serialization.workspaces.save(workspace); },
    /** Undo brings the old blocks back. */
    open(blocks, { undo = true } = {}) {
      Blockly.serialization.workspaces.load(blocks, workspace, { recordUndo: undo });
      if (!undo) workspace.clearUndo();
      workspace.scroll(16, 16);
    },
  };
}
