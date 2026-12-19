ALTER TYPE "MemberRole" ADD VALUE 'donor';
ALTER TYPE "MemberRole" ADD VALUE 'volunteer';

CREATE TABLE "MemberRoles" (
    "memberId" INTEGER NOT NULL REFERENCES "Member" (id) ON DELETE CASCADE,
    role "MemberRole" NOT NULL,
    PRIMARY KEY ("memberId", role)
);

INSERT INTO "MemberRoles" ("memberId", role)
SELECT id, role FROM "Member" WHERE role IS NOT NULL;
