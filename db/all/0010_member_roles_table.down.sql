UPDATE "Member" m
SET role = (
    SELECT mr.role
    FROM "MemberRoles" mr
    WHERE mr."memberId" = m.id
        AND mr.role IN ('board', 'mentee', 'mentor')
    ORDER BY mr.role
    LIMIT 1
);

DROP TABLE "MemberRoles";

ALTER TYPE "MemberRole" RENAME TO "MemberRole_old";

CREATE TYPE "MemberRole" AS ENUM ('board', 'mentee', 'mentor');

ALTER TABLE "Member"
    ALTER COLUMN role TYPE "MemberRole" USING role::TEXT::"MemberRole";

DROP TYPE "MemberRole_old";
