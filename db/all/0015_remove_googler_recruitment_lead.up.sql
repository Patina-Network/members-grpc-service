DELETE FROM "MemberRoles" WHERE role::TEXT IN ('googler', 'recruitment_lead');

ALTER TYPE "MemberRole" RENAME TO member_role_old;

CREATE TYPE "MemberRole" AS ENUM ('board', 'mentee', 'mentor', 'donor', 'volunteer');

ALTER TABLE "MemberRoles"
    ALTER COLUMN role TYPE "MemberRole" USING role::TEXT::"MemberRole";

DROP TYPE member_role_old;
