import { GitHubClient, LocalPostgresClient, SonarScannerClient } from "@tahminator/pipeline";
import { $ } from "bun";
import { readdir } from "node:fs/promises";
import path from "node:path";

import { exclusions } from "../../../../exclusions";
import { requiredEnv, SONAR_ORGANIZATION, SONAR_PROJECT_KEY } from "../consts";

async function main() {
  await using pgClient = await LocalPostgresClient.create({
    database: "members",
  });

  const { database, host, port, password, user } = pgClient.state;
  const databaseUrl = new URL(`postgresql://${host}:${port}/${database}`);
  databaseUrl.username = user;
  databaseUrl.password = password;
  databaseUrl.searchParams.set("sslmode", "disable");

  $.env({
    ...process.env,
    DATABASE_HOST: host,
    DATABASE_PORT: String(port),
    DATABASE_NAME: database,
    DATABASE_USER: user,
    DATABASE_PASSWORD: password,
    DATABASE_SSLMODE: "disable",
    DATABASE_URL: databaseUrl.toString(),
    SQLX_OFFLINE: "false",
  });

  await $`just migrate-ci up`;
  await $`cargo sqlx prepare -- --locked --all-targets`;
  await uploadSqlxMetadata();

  const sonarClient = new SonarScannerClient({
    auth: {
      token: requiredEnv("SONAR_TOKEN"),
    },
    scan: {
      additionalArgs: {
        "rust.lcov.reportPaths": "./lcov.info",
        "coverage.exclusions": `${exclusions}`,
      },
      organization: SONAR_ORGANIZATION,
      sourceCodeDir: "src",
      projectKey: SONAR_PROJECT_KEY,
    },
    run: {
      runTestsCmd: $`cargo clippy --locked --all-targets --message-format=json > clippy-report.json && cargo tarpaulin --locked --engine llvm --out lcov`,
    },
  });

  await sonarClient.runTests();
  await sonarClient.uploadTestCoverage();
}

/** The image builds compile with SQLX_OFFLINE, so they download this instead of preparing it again. */
async function uploadSqlxMetadata() {
  const directory = path.resolve(".sqlx");
  const files = (await readdir(directory)).map((file) => path.join(directory, file));

  const ghClient = await GitHubClient.createWithDefaultCiToken();
  await ghClient.uploadArtifact({
    // Downloaded by name in ci.yaml.
    name: "sqlx-metadata",
    files,
    rootDirectory: directory,
    retentionDays: 1,
  });
}

main()
  .then(() => {
    process.exit(0);
  })
  .catch((e) => {
    console.error(e);
    process.exit(1);
  });
