CREATE TYPE "Gender" AS ENUM ('male', 'female', 'non_binary', 'other');

ALTER TABLE "Member"
    ADD COLUMN "birthYear" INTEGER,
    ADD COLUMN gender "Gender";
