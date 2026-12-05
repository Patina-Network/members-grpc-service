import { GitHubClient } from "@tahminator/pipeline";
import yargs from "yargs";
import { hideBin } from "yargs/helpers";

import { GITHUB_OWNER, GITHUB_REPOSITORY, requiredEnv } from "../consts";
import { HELP_MESSAGE } from "./message";

const { prId } = await yargs(hideBin(process.argv))
  .option("prId", {
    type: "number",
    describe: "Pull request number",
    demandOption: true,
  })
  .strict()
  .parse();

async function main() {
  const appId = requiredEnv("_GITHUB_APP_APP_ID");
  const installationId = requiredEnv("_GITHUB_APP_INSTALLATION_ID");
  const privateKey = requiredEnv("_GITHUB_APP_PEM_CONTENT");

  const githubClient = await GitHubClient.createWithGithubAppToken({
    appId,
    installationId,
    privateKey,
  });

  await githubClient.sendPrMessage({
    prId,
    owner: GITHUB_OWNER,
    repository: GITHUB_REPOSITORY,
    message: HELP_MESSAGE,
  });
}

await main();
