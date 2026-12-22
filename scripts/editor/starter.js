// Prints the Python of the blocks that people start with or, for the tests, of every block there is.
import * as Blockly from "blockly";
import { STARTER, toPython } from "./blocks-to-python.js";
import every from "./every-block.json";

const workspace = new Blockly.Workspace();
let blocks = 0; // numbered, so that the result only changes when the blocks do
const numbered = JSON.parse(JSON.stringify(process.argv[2] === "every" ? every : STARTER), (_, v) => (v?.type ? { ...v, id: `b${++blocks}` } : v));
Blockly.serialization.workspaces.load(numbered, workspace);
console.log(toPython(workspace).trimEnd());
