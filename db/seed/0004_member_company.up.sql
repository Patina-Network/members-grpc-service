UPDATE "Member" AS m SET
    company = v.company
FROM (VALUES
    ('100000000000000001', 'Google'),
    ('100000000000000002', 'Example Bank'),
    ('100000000000000003', 'Google'),
    ('100000000000000004', 'Example Health')
) AS v (discord_id, company)
WHERE m."discordId" = v.discord_id;
