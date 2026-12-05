import { SQL } from "bun";

import { requiredEnv } from "../consts";

const STAGING_DATABASE_NAME = "members-stg";

export type StagingDatabase = {
  host: string;
  port: string;
  name: string;
  user: string;
  password: string;
  sslmode: string;
};

export function loadStagingDatabase(): StagingDatabase {
  const database = {
    host: requiredEnv("STAGING_MIGRATION_DATABASE_HOST"),
    port: requiredEnv("STAGING_MIGRATION_DATABASE_PORT"),
    name: requiredEnv("STAGING_MIGRATION_DATABASE_NAME"),
    user: requiredEnv("STAGING_MIGRATION_DATABASE_USER"),
    password: requiredEnv("STAGING_MIGRATION_DATABASE_PASSWORD"),
    sslmode: "require",
  };

  if (database.name !== STAGING_DATABASE_NAME) {
    throw new Error(`Refusing to clear a database other than ${STAGING_DATABASE_NAME}`);
  }

  return database;
}

export function migrationEnv(database: StagingDatabase) {
  return {
    ...process.env,
    DATABASE_HOST: database.host,
    DATABASE_PORT: database.port,
    DATABASE_NAME: database.name,
    DATABASE_USER: database.user,
    DATABASE_PASSWORD: database.password,
    DATABASE_SSLMODE: database.sslmode,
  };
}

export async function resetSchema(database: StagingDatabase) {
  const url = new URL(`postgresql://localhost/${database.name}`);
  url.hostname = database.host;
  url.port = database.port;
  url.username = database.user;
  url.password = database.password;
  url.searchParams.set("sslmode", database.sslmode);

  await using sql = new SQL(url.toString(), { database: database.name });

  await sql.begin(async (tx) => {
    await tx`
      DO $$
      DECLARE object record;
      BEGIN
        FOR object IN SELECT tablename FROM pg_tables WHERE schemaname = 'public'
        LOOP
          EXECUTE format('DROP TABLE IF EXISTS public.%I CASCADE', object.tablename);
        END LOOP;
        FOR object IN
          SELECT t.typname FROM pg_type t
          JOIN pg_namespace n ON n.oid = t.typnamespace
          WHERE n.nspname = 'public' AND t.typtype = 'e'
        LOOP
          EXECUTE format('DROP TYPE public.%I CASCADE', object.typname);
        END LOOP;
      END $$
    `;
  });
}
