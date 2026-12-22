ALTER TABLE "Member" ADD COLUMN role "MemberRole";

UPDATE "Member" m
SET role = (
    SELECT mr.role
    FROM "MemberRoles" mr
    WHERE mr."memberId" = m.id
        AND mr.role IN ('board', 'mentee', 'mentor')
    ORDER BY mr.role
    LIMIT 1
);
