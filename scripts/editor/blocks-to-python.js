// The blocks for writing a bot, and the Python they turn into. helpers.py has the functions they call.
import * as Blockly from "blockly";
import { Order, pythonGenerator as python } from "blockly/python";
import helpers from "./helpers.py";

const HUE = { plan: "#a86400", move: "#2c6fc4", act: "#c93a2b", sense: "#1c7f78", enemy: "#4a5f70", logic: "#3f7a37", repeat: "#a3541c", math: "#5b57a6", variable: "#93407f" };
const PLACES = [["the goal", "goal"], ["the nearest enemy", "enemy"], ["the enemy Scout", "enemy0"], ["the enemy Trooper", "enemy1"], ["the enemy Heavy", "enemy2"], ["the next checkpoint", "checkpoint"], ["the nearest scrap", "scrap"], ["the nearest repair square", "repair"]];
const ENEMIES = PLACES.filter(([, name]) => name.startsWith("enemy"));
const ACTIONS = ["blast", "guard", "brace", "dash", "burst", "lob"].map((a) => [a, a]);
const CARDS = [["Move 1", "move1"], ["Move 2", "move2"], ["Move 3", "move3"], ["Back", "back"], ["Left", "left"], ["Right", "right"], ["U-turn", "uturn"], ["Slide left", "slidel"], ["Slide right", "slider"]];
const ROBOTS = [["Scout", "0"], ["Trooper", "1"], ["Heavy", "2"]];

const pick = (name, options) => ({ type: "field_dropdown", name, options });
const does = (type, message0, args0, colour, tooltip) => ({ type, message0, args0, colour, tooltip, previousStatement: null, nextStatement: null });
const is = (type, message0, args0, tooltip) => ({ type, message0, args0, colour: HUE.sense, tooltip, output: "Boolean" });
const count = (type, message0, args0, tooltip) => ({ type, message0, args0, colour: HUE.sense, tooltip, output: "Number" });

Blockly.common.defineBlocksWithJsonArray([
  { type: "bot_plan", message0: "to program %1", args0: [pick("WHO", [["every robot", "all"], ...ROBOTS])], message1: "%1", args1: [{ type: "input_statement", name: "DO" }], colour: HUE.plan, tooltip: "Runs once a turn for each robot, Scout first. Blocks outside one of these do nothing." },
  does("bot_toward", "move toward %1", [pick("PLACE", PLACES)], HUE.move, "Plays the card that gets closest without falling. Does nothing if no card helps. The goal is a checkpoint, scrap or an enemy, depending on the mode."),
  does("bot_away", "move away from %1", [pick("PLACE", PLACES.slice(1))], HUE.move, "Plays the card that gets furthest away without falling."),
  does("bot_face", "turn to face %1", [pick("PLACE", PLACES)], HUE.move, "Plays a turning card, if one helps."),
  does("bot_play", "play a %1 card", [pick("CARD", CARDS)], HUE.move, "Plays the card if you have one left, even over an edge."),
  does("bot_wait", "leave a slot empty", [], HUE.move, "Does nothing for one slot."),
  does("bot_use", "use %1", [pick("ACTION", [["blast", "blast"], ["guard", "guard"], ["brace", "brace"], ["dash (Scout only)", "dash"], ["burst (Trooper only)", "burst"], ["lob at the nearest enemy (Heavy only)", "lob"]])], HUE.act, "Blast shoots ahead. Guard shoots whoever moves in front. Brace can't be shoved. Each costs 1 energy, or 2 for burst and lob. Does nothing without the energy."),
  does("bot_say", "print %1", [{ type: "input_value", name: "WHAT" }], HUE.math, "Shows up under the result when you test."),
  is("bot_enemy_ahead", "an enemy is straight ahead", [], "Whether a blast would hit an enemy, if everyone stayed where they are now."),
  is("bot_ahead", "a %1 is ahead", [pick("WHAT", [["drop", "drop"], ["wall or crate", "wall"]])], "Looks at the square in front of where the program so far should leave this robot."),
  is("bot_can", "a card gets me closer to %1", [pick("PLACE", PLACES)], "Whether “move toward” would find a card."),
  is("bot_have", "I have a %1 card", [pick("CARD", CARDS)], "All three robots share ten cards."),
  is("bot_mode", "the mode is %1", [pick("MODE", [["rally", "rally"], ["salvage", "salvage"], ["survival", "survival"]])], "Ranked matches pick the mode at random."),
  is("bot_kind", "this is the %1", [pick("KIND", ROBOTS)], ""),
  count("bot_distance", "steps to %1", [pick("PLACE", PLACES)], "Round walls and pits. 99 if there's no way there."),
  count("bot_number", "%1", [pick("WHAT", [["my health", "health"], ["my energy left", "energy"], ["my empty slots", "slots"], ["turn number", "turn"], ["turns left", "turns_left"], ["our score", "our_score"], ["their score", "their_score"]])], ""),
  does("bot_lob", "lob at %1 (Heavy only)", [pick("WHO", ENEMIES)], HUE.act, "Costs 2 energy and reaches 6 steps, over walls. Does nothing if they're further away."),
  { ...count("bot_enemy_number", "%2 of %1", [pick("WHO", ENEMIES), pick("WHAT", [["health", "health"], ["times destroyed", "destroyed"]])], "Health is 0 while it's destroyed."), colour: HUE.enemy },
  { ...count("bot_enemy_used", "times %1 used %2", [pick("WHO", ENEMIES), pick("ACTION", ACTIONS)], "Counted over the whole match so far."), colour: HUE.enemy },
  { ...is("bot_enemy_just_used", "%1 used %2 last turn", [pick("WHO", ENEMIES), pick("ACTION", ACTIONS)], "Always false on turn 1."), colour: HUE.enemy },
  { ...is("bot_enemy_moved", "%1 moved last turn", [pick("WHO", ENEMIES)], "Whether it ended the turn on another square."), colour: HUE.enemy },
  { ...is("bot_enemy_alive", "%1 is running", [pick("WHO", ENEMIES)], "In survival, a destroyed robot is out for good."), colour: HUE.enemy },
  { type: "bot_fill", message0: "until the program is full", message1: "%1", args1: [{ type: "input_statement", name: "DO" }], colour: HUE.repeat, previousStatement: null, nextStatement: null, tooltip: "Repeats until all five slots are taken. Gives up after 20 tries." },
]);

const to = python.forBlock;
const field = (b, name) => python.quote_(b.getFieldValue(name));
const says = (type, f, name) => { to[type] = (b) => `${f}(${name ? field(b, name) : ""})\n`; };
const gives = (type, f, name) => { to[type] = (b) => [`${f}(${name ? field(b, name) : ""})`, Order.FUNCTION_CALL]; };
says("bot_toward", "move_toward", "PLACE");
says("bot_away", "move_away", "PLACE");
says("bot_face", "turn_to", "PLACE");
says("bot_play", "play", "CARD");
says("bot_wait", "wait");
says("bot_use", "use", "ACTION");
gives("bot_enemy_ahead", "enemy_ahead");
gives("bot_ahead", "ahead", "WHAT");
gives("bot_can", "can_move_toward", "PLACE");
gives("bot_have", "have_card", "CARD");
gives("bot_distance", "distance", "PLACE");
gives("bot_number", "number", "WHAT");
to.bot_lob = (b) => `use('lob', ${field(b, "WHO")})\n`;
to.bot_enemy_number = (b) => [`enemy_number(${field(b, "WHO")}, ${field(b, "WHAT")})`, Order.FUNCTION_CALL];
to.bot_enemy_used = (b) => [`enemy_used(${field(b, "WHO")}, ${field(b, "ACTION")})`, Order.FUNCTION_CALL];
to.bot_enemy_just_used = (b) => [`enemy_just_used(${field(b, "WHO")}, ${field(b, "ACTION")})`, Order.FUNCTION_CALL];
gives("bot_enemy_moved", "enemy_moved", "WHO");
gives("bot_enemy_alive", "enemy_alive", "WHO");
to.bot_mode = (b) => [`game['mode'] == ${field(b, "MODE")}`, Order.RELATIONAL];
to.bot_kind = (b) => [`me['kind'] == ${b.getFieldValue("KIND")}`, Order.RELATIONAL];
to.bot_say = (b) => `print(${python.valueToCode(b, "WHAT", Order.NONE) || "''"})\n`;
// Blockly's own version of this imports a module that Monty doesn't have.
to.math_change = (b) => `${python.getVariableName(b.getFieldValue("VAR"))} += ${python.valueToCode(b, "DELTA", Order.NONE) || "0"}\n`;
to.bot_fill = (b) => `for _ in range(20):\n${python.INDENT}if full():\n${python.INDENT.repeat(2)}break\n${python.statementToCode(b, "DO")}`;

python.INDENT = "    ";
python.addReservedWords(["think", "new_game", "kind", ...[...helpers.matchAll(/^(?:def )?(\w+)(?:\(| = )/gm)].map((m) => m[1])].join(","));

const MARK = "# blocks: ";

/** The whole bot. Its last line keeps the blocks, so that they can be opened again. */
export function toPython(workspace, { keepBlocks = true } = {}) {
  python.init(workspace);
  const variables = Blockly.Variables.allUsedVarModels(workspace).map((v) => python.getVariableName(v.getId()));
  python.definitions_.variables = variables.map((v) => `${v} = 0  # lasts for the whole match`).join("\n");
  const plans = [], calls = [];
  for (const block of workspace.getTopBlocks(true)) {
    if (block.type !== "bot_plan" || !block.isEnabled()) continue;
    const who = block.getFieldValue("WHO"), name = `plan_${plans.length + 1}`;
    const body = python.statementToCode(block, "DO") || `${python.INDENT}pass\n`;
    const shared = variables.length ? `${python.INDENT}global ${variables.join(", ")}\n` : "";
    plans.push(`def ${name}():  # ${who === "all" ? "every robot" : ROBOTS[who][0]}\n${shared}${body}`);
    calls.push(who === "all" ? `            ${name}()\n` : `            if kind == ${who}:\n                ${name}()\n`);
  }
  const think = `def think(new_game):\n    start(new_game)\n    orders = []\n    for kind in range(3):  # Scout, Trooper, Heavy\n        if choose(kind):\n${calls.join("") || "            pass\n"}        orders.append(me['tape'])\n    return orders\n`;
  const code = python.finish([...plans, think].join("\n\n")).trim();
  const blocks = keepBlocks ? `\n\n${MARK}${JSON.stringify(Blockly.serialization.workspaces.save(workspace))}\n` : "";
  return `${code}\n\n\n${helpers.trim()}\n${blocks}`;
}

/** The blocks a bot was made of, or null if it was written in Python. */
export function blocksIn(code) {
  const at = code.lastIndexOf(`\n${MARK}`);
  if (at < 0) return null;
  try {
    return JSON.parse(code.slice(at + 1 + MARK.length));
  } catch {
    return null;
  }
}

const b = (type, rest = {}) => ({ type, ...rest });
const value = (block) => ({ block });
const num = (n) => ({ shadow: b("math_number", { fields: { NUM: n } }) });

export const STARTER = { blocks: { languageVersion: 0, blocks: [b("bot_plan", { x: 40, y: 40, fields: { WHO: "all" }, inputs: { DO: value(b("bot_fill", { inputs: { DO: value(
  b("controls_ifelse", { inputs: {
    IF0: value(b("logic_operation", { fields: { OP: "AND" }, inputs: { A: value(b("bot_enemy_ahead")), B: value(b("logic_compare", { fields: { OP: "GT" }, inputs: { A: value(b("bot_number", { fields: { WHAT: "energy" } })), B: num(0) } })) } })),
    DO0: value(b("bot_use", { fields: { ACTION: "blast" } })),
    ELSE: value(b("controls_ifelse", { inputs: {
      IF0: value(b("bot_can", { fields: { PLACE: "goal" } })),
      DO0: value(b("bot_toward", { fields: { PLACE: "goal" } })),
      ELSE: value(b("bot_use", { fields: { ACTION: "guard" } })),
    } })),
  } })) } })) } })] } };

const group = (name, colour, contents) => ({ kind: "category", name, colour, contents: contents.map((c) => ({ kind: "block", ...(typeof c === "string" ? { type: c } : c) })) });
export const TOOLBOX = { kind: "categoryToolbox", contents: [
  group("Robots", HUE.plan, ["bot_plan"]),
  group("Move", HUE.move, ["bot_toward", "bot_away", "bot_face", "bot_play", "bot_wait"]),
  group("Act", HUE.act, ["bot_use", "bot_lob"]),
  group("Look", HUE.sense, ["bot_enemy_ahead", "bot_can", "bot_ahead", "bot_have", "bot_mode", "bot_kind", "bot_distance", "bot_number"]),
  group("Enemies", HUE.enemy, [b("bot_enemy_just_used", { fields: { ACTION: "guard" } }), "bot_enemy_moved", "bot_enemy_alive", "bot_enemy_number", b("bot_enemy_used", { fields: { ACTION: "guard" } })]),
  group("Decide", HUE.logic, ["controls_if", "controls_ifelse", b("logic_compare", { inputs: { B: num(1) } }), "logic_operation", "logic_negate"]),
  group("Repeat", HUE.repeat, ["bot_fill", b("controls_repeat_ext", { inputs: { TIMES: num(3) } })]),
  group("Numbers", HUE.math, ["math_number", b("math_arithmetic", { inputs: { A: num(1), B: num(1) } }), b("math_random_int", { inputs: { FROM: num(1), TO: num(6) } }), b("bot_say", { inputs: { WHAT: { shadow: b("text", { fields: { TEXT: "hello" } }) } } })]),
  { kind: "category", name: "Variables", colour: HUE.variable, custom: "VARIABLE" },
] };

const darker = (hex) => `#${hex.match(/\w\w/g).map((v) => Math.round(parseInt(v, 16) * 0.75).toString(16).padStart(2, "0")).join("")}`;
const style = (hue) => ({ colourPrimary: hue, colourSecondary: hue, colourTertiary: darker(hue) });
export const theme = Blockly.Theme.defineTheme("rally", {
  name: "rally", base: Blockly.Themes.Zelos,
  blockStyles: { logic_blocks: style(HUE.logic), loop_blocks: style(HUE.repeat), math_blocks: style(HUE.math), text_blocks: style(HUE.math), variable_blocks: style(HUE.variable) },
  componentStyles: { workspaceBackgroundColour: "#eef1f0", toolboxBackgroundColour: "#29343c", toolboxForegroundColour: "#f3ede0", flyoutBackgroundColour: "#d5dbda", flyoutOpacity: 1, scrollbarColour: "#8b9a9f" },
  fontStyle: { family: '"Avenir Next", Avenir, "Segoe UI", system-ui, sans-serif', weight: "600", size: 11 },
});
