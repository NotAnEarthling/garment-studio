// Prüft GLB-Dateien mit dem offiziellen Khronos glTF-Validator.
// Aufruf: node tools/validate-gltf.mjs datei.glb [...]
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(process.cwd() + "/");
const validator = require("gltf-validator");

let failed = false;
for (const path of process.argv.slice(2)) {
  const report = await validator.validateBytes(new Uint8Array(readFileSync(path)));
  const { numErrors, numWarnings, numInfos } = report.issues;
  console.log(`${path}: ${numErrors} Fehler, ${numWarnings} Warnungen, ${numInfos} Hinweise`);
  for (const m of report.issues.messages.filter((m) => m.severity <= 1)) {
    console.log(`  [${m.severity === 0 ? "Fehler" : "Warnung"}] ${m.code} ${m.pointer ?? ""}: ${m.message}`);
  }
  if (numErrors > 0) failed = true;
}
process.exit(failed ? 1 : 0);
