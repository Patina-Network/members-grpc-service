import { runStagingCommand } from "../staging-db";

async function main() {
  await runStagingCommand("clear");
}

await main();
