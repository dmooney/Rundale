// Prints the Endpoint inputs for the labelled cases whose id starts with the
// first argument (default H), as JSON, so a live call can go through
// limerick-prod itself. Usage: tsx src/dump-inputs.ts H
import { fileURLToPath } from "node:url";
import { cases } from "./cases.js";
import { buildInput, loadPeople, loadPlaces } from "./world.js";

const repo = fileURLToPath(new URL("../../../../", import.meta.url));
const people = loadPeople(`${repo}mods/rundale/npcs.json`);
const places = loadPlaces(`${repo}mods/rundale/world.json`);
const prefix = process.argv[2] ?? "H";
const out = cases
  .filter((item) => item.id.startsWith(prefix))
  .map((item) => ({
    id: item.id,
    line: item.line,
    expected: item.expected,
    input: buildInput(item, people, places).values,
  }));
process.stdout.write(`${JSON.stringify(out)}\n`);
