use std::collections::HashMap;

use chrono::Utc;
use sqlx::PgPool;

use crate::domain::members::{
    AutocompleteField, CommunicationMethod, CreateMember, Gender, Member, MemberIdentifier,
    MemberRole, MemberSearch, MemberSearchPage, OperationOutcome, UpdateMember, normalize_set,
};

const SEARCH_FILTER: &str = r#"
    "archivedAt" IS NULL
    AND (
        cardinality($2::"MemberRole"[]) = 0
        OR EXISTS (
            SELECT 1
            FROM "MemberRoles"
            WHERE "MemberRoles"."memberId" = "Member".id
                AND "MemberRoles".role = ANY($2)
        )
    )
    AND (
        cardinality($3::text[]) = 0
        OR lower(career) IN (SELECT lower(value) FROM unnest($3) AS filter(value))
    )
    AND (
        cardinality($4::text[]) = 0
        OR lower(company) IN (SELECT lower(value) FROM unnest($4) AS filter(value))
    )
    AND (
        cardinality($5::text[]) = 0
        OR lower(industry) IN (SELECT lower(value) FROM unnest($5) AS filter(value))
    )
    AND (
        cardinality($6::text[]) = 0
        OR lower(school) IN (SELECT lower(value) FROM unnest($6) AS filter(value))
    )
    AND (
        cardinality($7::text[]) = 0
        OR lower(grad_date) IN (SELECT lower(value) FROM unnest($7) AS filter(value))
    )
    AND (
        $1 = ''
        OR id::text = $1
        OR EXISTS (
            SELECT 1
            FROM unnest(ARRAY[
                "firstName",
                "lastName",
                "discordId",
                "discordUsername",
                "instagramUsername",
                "linkedinUsername"
            ]) AS field(value)
            WHERE value ILIKE '%' || $1 || '%'
        )
        OR EXISTS (
            SELECT 1
            FROM "UserEmails"
            WHERE "UserEmails"."memberId" = "Member".id
                AND "UserEmails".email ILIKE '%' || $1 || '%'
        )
    )
    AND (cardinality($8::"Gender"[]) = 0 OR gender = ANY($8))
    AND ($9::int IS NULL OR "birthYear" >= $9)
    AND ($10::int IS NULL OR "birthYear" <= $10)
"#;

#[derive(sqlx::FromRow)]
struct MemberRow {
    id: i32,
    first_name: String,
    last_name: String,
    joined_at: chrono::DateTime<Utc>,
    discord_id: Option<String>,
    discord_username: Option<String>,
    linkedin_username: Option<String>,
    instagram_username: Option<String>,
    career: Option<String>,
    company: Option<String>,
    industry: Option<String>,
    profile: Option<String>,
    school: Option<String>,
    grad_date: Option<String>,
    birth_year: Option<i32>,
    gender: Option<Gender>,
    updated_at: chrono::DateTime<Utc>,
    archived_at: Option<chrono::DateTime<Utc>>,
}

impl From<MemberRow> for Member {
    fn from(row: MemberRow) -> Self {
        Self {
            id: row.id,
            // Filled from "UserEmails"
            email: String::new(),
            first_name: row.first_name,
            last_name: row.last_name,
            joined_at: row.joined_at,
            discord_id: row.discord_id,
            discord_username: row.discord_username,
            linkedin_username: row.linkedin_username,
            instagram_username: row.instagram_username,
            career: row.career,
            company: row.company,
            industry: row.industry,
            profile: row.profile,
            school: row.school,
            grad_date: row.grad_date,
            updated_at: row.updated_at,
            archived_at: row.archived_at,
            roles: vec![],
            preferred_communications: vec![],
            secondary_emails: vec![],
            birth_year: row.birth_year,
            gender: row.gender,
        }
    }
}

pub trait MembersRepository: Send + Sync + 'static {
    fn get(
        &self,
        identifier: MemberIdentifier,
    ) -> impl Future<Output = Result<Option<Member>, sqlx::Error>> + Send;

    fn list(
        &self,
        include_archived: bool,
        after: Option<i32>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<Member>, sqlx::Error>> + Send;

    fn search(
        &self,
        search: MemberSearch,
    ) -> impl Future<Output = Result<MemberSearchPage, sqlx::Error>> + Send;

    fn create_member(
        &self,
        input: CreateMember,
    ) -> impl Future<Output = Result<Member, sqlx::Error>> + Send;

    fn update_member(
        &self,
        input: UpdateMember,
    ) -> impl Future<Output = Result<Member, sqlx::Error>> + Send;

    fn update_operation(
        &self,
        input: UpdateMember,
    ) -> impl Future<Output = Result<OperationOutcome, sqlx::Error>> + Send;

    fn archive_member(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<Member, sqlx::Error>> + Send;

    fn archive_operation(
        &self,
        member_id: i32,
    ) -> impl Future<Output = Result<OperationOutcome, sqlx::Error>> + Send;

    fn autocomplete(
        &self,
        field: AutocompleteField,
        query: String,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<String>, sqlx::Error>> + Send;
}

#[derive(Clone)]
pub struct PgMembersRepository {
    pool: PgPool,
}

impl PgMembersRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    async fn count_active(pool: &PgPool) -> Result<u64, sqlx::Error> {
        let total: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM "Member" WHERE "archivedAt" IS NULL"#)
                .fetch_one(pool)
                .await?;

        Ok(total as u64)
    }

    async fn count_matching(pool: &PgPool, search: &MemberSearch) -> Result<u64, sqlx::Error> {
        let sql = format!(r#"SELECT count(*) FROM "Member" WHERE {SEARCH_FILTER}"#);

        let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(&search.query)
            .bind(&search.filters.roles)
            .bind(&search.filters.careers)
            .bind(&search.filters.companies)
            .bind(&search.filters.industries)
            .bind(&search.filters.schools)
            .bind(&search.filters.grad_dates)
            .bind(&search.filters.genders)
            .bind(search.filters.min_birth_year)
            .bind(search.filters.max_birth_year)
            .fetch_one(pool)
            .await?;

        Ok(total as u64)
    }

    async fn find_page(
        pool: &PgPool,
        search: &MemberSearch,
        page: u32,
    ) -> Result<Vec<Member>, sqlx::Error> {
        let sql = format!(
            r#"
            SELECT
                id,
                "firstName" AS first_name,
                "lastName" AS last_name,
                "joinedAt" AS joined_at,
                "discordId" AS discord_id,
                "discordUsername" AS discord_username,
                "linkedinUsername" AS linkedin_username,
                "instagramUsername" AS instagram_username,
                career,
                company,
                industry,
                profile,
                school,
                grad_date,
                "birthYear" AS birth_year,
                gender,
                "updatedAt" AS updated_at,
                "archivedAt" AS archived_at
            FROM "Member"
            WHERE {SEARCH_FILTER}
            ORDER BY id DESC
            LIMIT $11 OFFSET $12
            "#
        );
        let page_size = i64::from(search.page_size());

        let rows: Vec<MemberRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&search.query)
            .bind(&search.filters.roles)
            .bind(&search.filters.careers)
            .bind(&search.filters.companies)
            .bind(&search.filters.industries)
            .bind(&search.filters.schools)
            .bind(&search.filters.grad_dates)
            .bind(&search.filters.genders)
            .bind(search.filters.min_birth_year)
            .bind(search.filters.max_birth_year)
            .bind(page_size)
            .bind(i64::from(page - 1) * page_size)
            .fetch_all(pool)
            .await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn load_preferences<'e, E>(
        &self,
        member_ids: &[i32],
        executor: E,
    ) -> Result<HashMap<i32, Vec<CommunicationMethod>>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let mut preferences = HashMap::<i32, Vec<CommunicationMethod>>::new();
        if member_ids.is_empty() {
            return Ok(preferences);
        }
        let rows = sqlx::query!(
            r#"
            SELECT
                member_id,
                method AS "method: CommunicationMethod"
            FROM
                user_preferred_communication
            WHERE
                member_id = ANY($1)
            ORDER BY
                member_id,
                method
            "#,
            member_ids,
        )
        .fetch_all(executor)
        .await?;
        for row in rows {
            preferences
                .entry(row.member_id)
                .or_default()
                .push(row.method);
        }
        Ok(preferences)
    }

    async fn load_member_preferences<'e, E>(
        &self,
        member_id: i32,
        executor: E,
    ) -> Result<Vec<CommunicationMethod>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        Ok(self
            .load_preferences(&[member_id], executor)
            .await?
            .remove(&member_id)
            .unwrap_or_default())
    }

    async fn load_roles<'e, E>(
        &self,
        member_ids: &[i32],
        executor: E,
    ) -> Result<HashMap<i32, Vec<MemberRole>>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let mut roles = HashMap::<i32, Vec<MemberRole>>::new();
        if member_ids.is_empty() {
            return Ok(roles);
        }
        let rows = sqlx::query!(
            r#"
            SELECT
                "memberId" AS member_id,
                role AS "role: MemberRole"
            FROM
                "MemberRoles"
            WHERE
                "memberId" = ANY($1)
            ORDER BY
                "memberId",
                role
            "#,
            member_ids,
        )
        .fetch_all(executor)
        .await?;
        for row in rows {
            roles.entry(row.member_id).or_default().push(row.role);
        }
        Ok(roles)
    }

    async fn load_member_roles<'e, E>(
        &self,
        member_id: i32,
        executor: E,
    ) -> Result<Vec<MemberRole>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        Ok(self
            .load_roles(&[member_id], executor)
            .await?
            .remove(&member_id)
            .unwrap_or_default())
    }

    async fn load_emails<'e, E>(
        &self,
        member_ids: &[i32],
        executor: E,
    ) -> Result<HashMap<i32, (String, Vec<String>)>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let mut emails = HashMap::<i32, (String, Vec<String>)>::new();
        if member_ids.is_empty() {
            return Ok(emails);
        }
        let rows = sqlx::query!(
            r#"
            SELECT
                "memberId" AS member_id,
                email,
                "isPrimary" AS is_primary
            FROM
                "UserEmails"
            WHERE
                "memberId" = ANY($1)
            "#,
            member_ids,
        )
        .fetch_all(executor)
        .await?;
        for row in rows {
            let entry = emails.entry(row.member_id).or_default();
            if row.is_primary {
                entry.0 = row.email;
            } else {
                entry.1.push(row.email);
            }
        }
        Ok(emails)
    }

    async fn load_member_emails<'e, E>(
        &self,
        member_id: i32,
        executor: E,
    ) -> Result<(String, Vec<String>), sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        Ok(self
            .load_emails(&[member_id], executor)
            .await?
            .remove(&member_id)
            .unwrap_or_default())
    }

    async fn insert_secondary_emails(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        member_id: i32,
        emails: &[String],
    ) -> Result<(), sqlx::Error> {
        sqlx::query!(
            r#"
            INSERT INTO "UserEmails"
                ("memberId", email, "isPrimary")
            SELECT
                $1,
                unnest($2::text[]),
                false
            "#,
            member_id,
            emails,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn insert_primary_email(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        member_id: i32,
        email: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query!(
            r#"
            INSERT INTO "UserEmails"
                ("memberId", email, "isPrimary")
            VALUES
                ($1, $2, true)
            "#,
            member_id,
            email,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn replace_preferences(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        member_id: i32,
        values: &[CommunicationMethod],
    ) -> Result<(), sqlx::Error> {
        sqlx::query!(
            r#"
            DELETE FROM
                user_preferred_communication
            WHERE
                member_id = $1
            "#,
            member_id
        )
        .execute(&mut **tx)
        .await?;
        sqlx::query!(
            r#"
            INSERT INTO user_preferred_communication
                (member_id, method)
            SELECT
                $1,
                unnest($2::communication_method[])
            "#,
            member_id,
            values as &[CommunicationMethod],
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn replace_roles(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        member_id: i32,
        values: &[MemberRole],
    ) -> Result<(), sqlx::Error> {
        sqlx::query!(
            r#"
            DELETE FROM
                "MemberRoles"
            WHERE
                "memberId" = $1
            "#,
            member_id
        )
        .execute(&mut **tx)
        .await?;
        sqlx::query!(
            r#"
            INSERT INTO "MemberRoles"
                ("memberId", role)
            SELECT
                $1,
                unnest($2::"MemberRole"[])
            "#,
            member_id,
            values as &[MemberRole],
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn lock_member(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        member_id: i32,
    ) -> Result<Member, sqlx::Error> {
        let mut member: Member = sqlx::query_as!(
            MemberRow,
            r#"
            SELECT
                id,
                "firstName" AS first_name,
                "lastName" AS last_name,
                "joinedAt" AS joined_at,
                "discordId" AS discord_id,
                "discordUsername" AS discord_username,
                "linkedinUsername" AS linkedin_username,
                "instagramUsername" AS instagram_username,
                career,
                company,
                industry,
                school,
                grad_date,
                profile,
                "birthYear" AS birth_year,
                gender as "gender: Gender",
                "updatedAt" AS updated_at,
                "archivedAt" AS archived_at
            FROM
                "Member"
            WHERE
                id = $1
            FOR UPDATE
            "#,
            member_id
        )
        .fetch_one(&mut **tx)
        .await?
        .into();
        member.preferred_communications =
            self.load_member_preferences(member.id, &mut **tx).await?;
        member.roles = self.load_member_roles(member.id, &mut **tx).await?;
        (member.email, member.secondary_emails) =
            self.load_member_emails(member.id, &mut **tx).await?;
        Ok(member)
    }

    async fn write_update(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        before: &Member,
        after: Member,
    ) -> Result<Member, sqlx::Error> {
        let row: Member = sqlx::query_as!(
            MemberRow,
            r#"
            UPDATE
                "Member"
            SET
                "firstName" = $2,
                "lastName" = $3,
                "joinedAt" = $4,
                "discordId" = $5,
                "discordUsername" = $6,
                "linkedinUsername" = $7,
                "instagramUsername" = $8,
                career = $9,
                industry = $10,
                profile = $11,
                "updatedAt" = $12,
                school = $13,
                grad_date = $14,
                company = $15,
                "birthYear" = $16,
                "gender" = $17
            WHERE
                id = $1
            RETURNING
                id,
                "firstName" AS first_name,
                "lastName" AS last_name,
                "joinedAt" AS joined_at,
                "discordId" AS discord_id,
                "discordUsername" AS discord_username,
                "linkedinUsername" AS linkedin_username,
                "instagramUsername" AS instagram_username,
                career,
                company,
                industry,
                school,
                grad_date,
                profile,
                "birthYear" AS birth_year,
                gender as "gender: Gender",
                "updatedAt" AS updated_at,
                "archivedAt" AS archived_at
            "#,
            before.id,
            after.first_name,
            after.last_name,
            after.joined_at,
            after.discord_id,
            after.discord_username,
            after.linkedin_username,
            after.instagram_username,
            after.career,
            after.industry,
            after.profile,
            Utc::now(),
            after.school,
            after.grad_date,
            after.company,
            after.birth_year,
            after.gender as Option<Gender>
        )
        .fetch_one(&mut **tx)
        .await?
        .into();
        if after.preferred_communications != before.preferred_communications {
            self.replace_preferences(tx, before.id, &after.preferred_communications)
                .await?;
        }
        if after.roles != before.roles {
            self.replace_roles(tx, before.id, &after.roles).await?;
        }

        let secondaries_changed = after.secondary_emails != before.secondary_emails;
        if secondaries_changed {
            sqlx::query!(
                r#"
                DELETE FROM
                    "UserEmails"
                WHERE
                    "memberId" = $1
                    AND NOT "isPrimary"
                "#,
                before.id
            )
            .execute(&mut **tx)
            .await?;
        }
        if after.email != before.email {
            sqlx::query!(
                r#"
                DELETE FROM
                    "UserEmails"
                WHERE
                    "memberId" = $1
                    AND "isPrimary"
                "#,
                before.id
            )
            .execute(&mut **tx)
            .await?;
            self.insert_primary_email(tx, before.id, &after.email)
                .await?;
        }
        if secondaries_changed && !after.secondary_emails.is_empty() {
            self.insert_secondary_emails(tx, before.id, &after.secondary_emails)
                .await?;
        }

        Ok(Member {
            email: after.email,
            roles: after.roles,
            preferred_communications: after.preferred_communications,
            secondary_emails: after.secondary_emails,
            ..row
        })
    }

    async fn archive(&self, member_id: i32) -> Result<(Member, bool), sqlx::Error> {
        let updated = sqlx::query_as!(
            MemberRow,
            r#"
            UPDATE
                "Member"
            SET
                "archivedAt" = $2,
                "updatedAt" = $2
            WHERE
                id = $1
                AND "archivedAt" IS NULL
            RETURNING
                id,
                "firstName" AS first_name,
                "lastName" AS last_name,
                "joinedAt" AS joined_at,
                "discordId" AS discord_id,
                "discordUsername" AS discord_username,
                "linkedinUsername" AS linkedin_username,
                "instagramUsername" AS instagram_username,
                career,
                company,
                industry,
                school,
                grad_date,
                profile,
                "birthYear" AS birth_year,
                gender as "gender: Gender",
                "updatedAt" AS updated_at,
                "archivedAt" AS archived_at
            "#,
            member_id,
            Utc::now()
        )
        .fetch_optional(&self.pool)
        .await?;
        let changed = updated.is_some();

        let row = match updated {
            Some(row) => row,
            None => {
                sqlx::query_as!(
                    MemberRow,
                    r#"
                SELECT
                    id,
                    "firstName" AS first_name,
                    "lastName" AS last_name,
                    "joinedAt" AS joined_at,
                    "discordId" AS discord_id,
                    "discordUsername" AS discord_username,
                    "linkedinUsername" AS linkedin_username,
                    "instagramUsername" AS instagram_username,
                    career,
                    company,
                    industry,
                    school,
                    grad_date,
                    profile,
                    "birthYear" AS birth_year,
                    gender as "gender: Gender",
                    "updatedAt" AS updated_at,
                    "archivedAt" AS archived_at
                FROM
                    "Member"
                WHERE
                    id = $1
                "#,
                    member_id
                )
                .fetch_one(&self.pool)
                .await?
            }
        };

        let mut member: Member = row.into();
        member.preferred_communications =
            self.load_member_preferences(member.id, &self.pool).await?;
        member.roles = self.load_member_roles(member.id, &self.pool).await?;
        (member.email, member.secondary_emails) =
            self.load_member_emails(member.id, &self.pool).await?;
        Ok((member, changed))
    }
}

impl MembersRepository for PgMembersRepository {
    async fn get(&self, identifier: MemberIdentifier) -> Result<Option<Member>, sqlx::Error> {
        let row = match identifier {
            MemberIdentifier::Id(id) => {
                sqlx::query_as!(
                    MemberRow,
                    r#"
                    SELECT
                        id,
                        "firstName" AS first_name,
                        "lastName" AS last_name,
                        "joinedAt" AS joined_at,
                        "discordId" AS discord_id,
                        "discordUsername" AS discord_username,
                        "linkedinUsername" AS linkedin_username,
                        "instagramUsername" AS instagram_username,
                        career,
                        company,
                        industry,
                        school,
                        grad_date,
                        profile,
                        "birthYear" AS birth_year,
                        gender as "gender: Gender",
                        "updatedAt" AS updated_at,
                        "archivedAt" AS archived_at
                    FROM
                        "Member"
                    WHERE
                        id = $1
                    "#,
                    id
                )
                .fetch_optional(&self.pool)
                .await
            }
            MemberIdentifier::Email(email) => {
                sqlx::query_as!(
                    MemberRow,
                    r#"
                    SELECT
                        id,
                        "firstName" AS first_name,
                        "lastName" AS last_name,
                        "joinedAt" AS joined_at,
                        "discordId" AS discord_id,
                        "discordUsername" AS discord_username,
                        "linkedinUsername" AS linkedin_username,
                        "instagramUsername" AS instagram_username,
                        career,
                        company,
                        industry,
                        school,
                        grad_date,
                        profile,
                        "birthYear" AS birth_year,
                        gender as "gender: Gender",
                        "updatedAt" AS updated_at,
                        "archivedAt" AS archived_at
                    FROM
                        "Member"
                    WHERE
                        id = (
                            SELECT
                                "memberId"
                            FROM
                                "UserEmails"
                            WHERE
                                email = $1
                                AND "isPrimary"
                        )
                    "#,
                    email
                )
                .fetch_optional(&self.pool)
                .await
            }
            MemberIdentifier::DiscordId(id) => {
                sqlx::query_as!(
                    MemberRow,
                    r#"
                    SELECT
                        id,
                        "firstName" AS first_name,
                        "lastName" AS last_name,
                        "joinedAt" AS joined_at,
                        "discordId" AS discord_id,
                        "discordUsername" AS discord_username,
                        "linkedinUsername" AS linkedin_username,
                        "instagramUsername" AS instagram_username,
                        career,
                        company,
                        industry,
                        school,
                        grad_date,
                        profile,
                        "birthYear" AS birth_year,
                        gender as "gender: Gender",
                        "updatedAt" AS updated_at,
                        "archivedAt" AS archived_at
                    FROM
                        "Member"
                    WHERE
                        "discordId" = $1
                    "#,
                    id
                )
                .fetch_optional(&self.pool)
                .await
            }
        }?;
        let mut member = row.map(Member::from);
        if let Some(member) = &mut member {
            member.preferred_communications =
                self.load_member_preferences(member.id, &self.pool).await?;
            member.roles = self.load_member_roles(member.id, &self.pool).await?;
            (member.email, member.secondary_emails) =
                self.load_member_emails(member.id, &self.pool).await?;
        }
        Ok(member)
    }

    async fn list(
        &self,
        include_archived: bool,
        after: Option<i32>,
        limit: i64,
    ) -> Result<Vec<Member>, sqlx::Error> {
        let rows = sqlx::query_as!(
            MemberRow,
            r#"
            SELECT
                id,
                "firstName" AS first_name,
                "lastName" AS last_name,
                "joinedAt" AS joined_at,
                "discordId" AS discord_id,
                "discordUsername" AS discord_username,
                "linkedinUsername" AS linkedin_username,
                "instagramUsername" AS instagram_username,
                career,
                company,
                industry,
                school,
                grad_date,
                profile,
                "birthYear" AS birth_year,
                gender as "gender: Gender",
                "updatedAt" AS updated_at,
                "archivedAt" AS archived_at
            FROM
                "Member"
            WHERE
                ($1 OR "archivedAt" IS NULL)
                AND ($2::integer IS NULL OR id > $2)
            ORDER BY
                id ASC
            LIMIT
                $3
            "#,
            include_archived,
            after,
            limit
        )
        .fetch_all(&self.pool)
        .await?;
        let mut members: Vec<Member> = rows.into_iter().map(Into::into).collect();
        let ids: Vec<i32> = members.iter().map(|member| member.id).collect();
        let mut preferences = self.load_preferences(&ids, &self.pool).await?;
        let mut roles = self.load_roles(&ids, &self.pool).await?;
        let mut emails = self.load_emails(&ids, &self.pool).await?;
        for member in &mut members {
            member.preferred_communications = preferences.remove(&member.id).unwrap_or_default();
            member.roles = roles.remove(&member.id).unwrap_or_default();
            (member.email, member.secondary_emails) = emails.remove(&member.id).unwrap_or_default();
        }
        Ok(members)
    }

    async fn search(&self, search: MemberSearch) -> Result<MemberSearchPage, sqlx::Error> {
        let total = Self::count_active(&self.pool).await?;
        let matching_total = Self::count_matching(&self.pool, &search).await?;
        let (page, pages) = search.resolve_page(matching_total);

        let mut members = Self::find_page(&self.pool, &search, page).await?;

        let ids: Vec<i32> = members.iter().map(|member| member.id).collect();
        let mut preferences = self.load_preferences(&ids, &self.pool).await?;
        let mut roles = self.load_roles(&ids, &self.pool).await?;
        let mut emails = self.load_emails(&ids, &self.pool).await?;
        for member in &mut members {
            member.preferred_communications = preferences.remove(&member.id).unwrap_or_default();
            member.roles = roles.remove(&member.id).unwrap_or_default();
            (member.email, member.secondary_emails) = emails.remove(&member.id).unwrap_or_default();
        }

        Ok(MemberSearchPage {
            members,
            total,
            matching_total,
            page,
            pages,
        })
    }

    async fn create_member(&self, input: CreateMember) -> Result<Member, sqlx::Error> {
        let now = Utc::now();
        let mut tx = self.pool.begin().await?;
        let preferences = normalize_set(input.preferred_communications.unwrap_or_default());
        let roles = normalize_set(input.roles.unwrap_or_default());
        let secondary_emails = input.secondary_emails.unwrap_or_default();

        let mut member: Member = sqlx::query_as!(
            MemberRow,
            r#"
            INSERT INTO "Member"
                ("firstName", "lastName", "joinedAt", "discordId", "discordUsername",
                 "linkedinUsername", "instagramUsername", career, industry, profile, "updatedAt", school, grad_date, company, "birthYear", gender)
            VALUES
                ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            RETURNING
                id,
                "firstName" AS first_name,
                "lastName" AS last_name,
                "joinedAt" AS joined_at,
                "discordId" AS discord_id,
                "discordUsername" AS discord_username,
                "linkedinUsername" AS linkedin_username,
                "instagramUsername" AS instagram_username,
                career,
                company,
                industry,
                school,
                grad_date,
                profile,
                "birthYear" AS birth_year,
                gender as "gender: Gender",
                "updatedAt" AS updated_at,
                "archivedAt" AS archived_at
            "#,
            input.first_name,
            input.last_name,
            input.joined_at.unwrap_or(now),
            input.discord_id,
            input.discord_username,
            input.linkedin_username,
            input.instagram_username,
            input.career,
            input.industry,
            input.profile,
            now,
            input.school,
            input.grad_date,
            input.company,
            input.birth_year,
            input.gender as Option<Gender>
        )
        .fetch_one(&mut *tx)
        .await?
        .into();
        if !preferences.is_empty() {
            self.replace_preferences(&mut tx, member.id, &preferences)
                .await?;
        }
        member.preferred_communications = preferences;
        if !roles.is_empty() {
            self.replace_roles(&mut tx, member.id, &roles).await?;
        }
        member.roles = roles;
        self.insert_primary_email(&mut tx, member.id, &input.email)
            .await?;
        member.email = input.email;
        if !secondary_emails.is_empty() {
            self.insert_secondary_emails(&mut tx, member.id, &secondary_emails)
                .await?;
        }
        member.secondary_emails = secondary_emails;
        tx.commit().await?;
        Ok(member)
    }

    async fn update_member(&self, input: UpdateMember) -> Result<Member, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let before = self.lock_member(&mut tx, input.member_id).await?;
        let after = input.apply(&before)?;
        let after = self.write_update(&mut tx, &before, after).await?;
        tx.commit().await?;

        Ok(after)
    }

    async fn update_operation(&self, input: UpdateMember) -> Result<OperationOutcome, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let before = self.lock_member(&mut tx, input.member_id).await?;
        let after = input.apply(&before)?;
        let outcome = if after == before {
            OperationOutcome::Unchanged(after)
        } else {
            let after = self.write_update(&mut tx, &before, after).await?;
            OperationOutcome::Updated {
                before: Box::new(before),
                after: Box::new(after),
            }
        };
        tx.commit().await?;

        Ok(outcome)
    }

    async fn archive_member(&self, member_id: i32) -> Result<Member, sqlx::Error> {
        Ok(self.archive(member_id).await?.0)
    }

    async fn archive_operation(&self, member_id: i32) -> Result<OperationOutcome, sqlx::Error> {
        let (member, changed) = self.archive(member_id).await?;
        Ok(if changed {
            OperationOutcome::Archived(member)
        } else {
            OperationOutcome::Unchanged(member)
        })
    }

    async fn autocomplete(
        &self,
        field: AutocompleteField,
        query: String,
        limit: i64,
    ) -> Result<Vec<String>, sqlx::Error> {
        let pattern = format!("%{query}%");

        match field {
            AutocompleteField::Career => {
                sqlx::query_scalar!(
                    r#"
                    SELECT
                        career AS "career!"
                    FROM
                        "Member"
                    WHERE
                        career IS NOT NULL
                        AND career ILIKE $1
                    GROUP BY
                        career
                    ORDER BY
                        COUNT(*) DESC,
                        career ASC
                    LIMIT
                        $2
                    "#,
                    pattern,
                    limit
                )
                .fetch_all(&self.pool)
                .await
            }
            AutocompleteField::Company => {
                sqlx::query_scalar!(
                    r#"
                    SELECT
                        company AS "company!"
                    FROM
                        "Member"
                    WHERE
                        company IS NOT NULL
                        AND company ILIKE $1
                    GROUP BY
                        company
                    ORDER BY
                        COUNT(*) DESC,
                        company ASC
                    LIMIT
                        $2
                    "#,
                    pattern,
                    limit
                )
                .fetch_all(&self.pool)
                .await
            }
            AutocompleteField::Industry => {
                sqlx::query_scalar!(
                    r#"
                    SELECT
                        industry AS "industry!"
                    FROM
                        "Member"
                    WHERE
                        industry IS NOT NULL
                        AND industry ILIKE $1
                    GROUP BY
                        industry
                    ORDER BY
                        COUNT(*) DESC,
                        industry ASC
                    LIMIT
                        $2
                    "#,
                    pattern,
                    limit
                )
                .fetch_all(&self.pool)
                .await
            }
            AutocompleteField::School => {
                sqlx::query_scalar!(
                    r#"
                    SELECT
                        school AS "school!"
                    FROM
                        "Member"
                    WHERE
                        school ~ '\S'
                        AND school ILIKE $1
                    GROUP BY
                        school
                    ORDER BY
                        COUNT(*) DESC,
                        school ASC
                    LIMIT
                        $2
                    "#,
                    pattern,
                    limit
                )
                .fetch_all(&self.pool)
                .await
            }
            AutocompleteField::GradDate => {
                sqlx::query_scalar!(
                    r#"
                    SELECT
                        grad_date AS "grad_date!"
                    FROM
                        "Member"
                    WHERE
                        grad_date ~ '\S'
                        AND grad_date ILIKE $1
                    GROUP BY
                        grad_date
                    ORDER BY
                        COUNT(*) DESC,
                        grad_date ASC
                    LIMIT
                        $2
                    "#,
                    pattern,
                    limit
                )
                .fetch_all(&self.pool)
                .await
            }
        }
    }
}

#[cfg(test)]
pub mod fake {
    use std::collections::BTreeMap;

    use chrono::DateTime;

    use super::*;

    #[derive(Clone)]
    pub enum FakeMembersRepository {
        Unavailable,
        Hang,
        Stored(Vec<Member>),
    }

    impl FakeMembersRepository {
        async fn with<T>(
            &self,
            f: impl FnOnce(&[Member]) -> Result<T, sqlx::Error>,
        ) -> Result<T, sqlx::Error> {
            match self {
                Self::Unavailable => Err(sqlx::Error::PoolClosed),
                Self::Hang => std::future::pending().await,
                Self::Stored(members) => f(members),
            }
        }
    }

    fn matches_any(value: Option<&str>, filter: &[String]) -> bool {
        filter.is_empty()
            || value.is_some_and(|value| {
                filter
                    .iter()
                    .any(|wanted| wanted.to_lowercase() == value.to_lowercase())
            })
    }

    fn find(members: &[Member], id: i32) -> Result<Member, sqlx::Error> {
        members
            .iter()
            .find(|member| member.id == id)
            .cloned()
            .ok_or(sqlx::Error::RowNotFound)
    }

    fn archive(members: &[Member], id: i32) -> Result<(Member, bool), sqlx::Error> {
        let mut member = find(members, id)?;
        let changed = member.archived_at.is_none();
        member.archived_at.get_or_insert(DateTime::UNIX_EPOCH);
        Ok((member, changed))
    }

    impl MembersRepository for FakeMembersRepository {
        async fn get(&self, identifier: MemberIdentifier) -> Result<Option<Member>, sqlx::Error> {
            self.with(|members| {
                Ok(members
                    .iter()
                    .find(|member| match &identifier {
                        MemberIdentifier::Id(id) => member.id == *id,
                        MemberIdentifier::Email(email) => &member.email == email,
                        MemberIdentifier::DiscordId(id) => member.discord_id.as_ref() == Some(id),
                    })
                    .cloned())
            })
            .await
        }

        async fn list(
            &self,
            include_archived: bool,
            after: Option<i32>,
            limit: i64,
        ) -> Result<Vec<Member>, sqlx::Error> {
            self.with(|members| {
                Ok(members
                    .iter()
                    .filter(|member| include_archived || member.archived_at.is_none())
                    .filter(|member| after.is_none_or(|after| member.id > after))
                    .take(limit as usize)
                    .cloned()
                    .collect())
            })
            .await
        }

        async fn search(&self, search: MemberSearch) -> Result<MemberSearchPage, sqlx::Error> {
            self.with(|members| {
                let active: Vec<_> = members.iter().filter(|m| m.archived_at.is_none()).collect();
                let total = active.len() as u64;

                let mut matching: Vec<_> = active
                    .into_iter()
                    .filter(|m| {
                        let filters = &search.filters;
                        let filters_match = (filters.roles.is_empty()
                            || m.roles.iter().any(|role| filters.roles.contains(role)))
                            && matches_any(m.career.as_deref(), &filters.careers)
                            && matches_any(m.company.as_deref(), &filters.companies)
                            && matches_any(m.industry.as_deref(), &filters.industries)
                            && matches_any(m.school.as_deref(), &filters.schools)
                            && matches_any(m.grad_date.as_deref(), &filters.grad_dates);
                        let text_matches = search.query.is_empty()
                            || m.id.to_string() == search.query
                            || [
                                Some(m.first_name.as_str()),
                                Some(m.last_name.as_str()),
                                m.discord_id.as_deref(),
                                m.discord_username.as_deref(),
                                m.instagram_username.as_deref(),
                                m.linkedin_username.as_deref(),
                            ]
                            .into_iter()
                            .flatten()
                            .chain(std::iter::once(m.email.as_str()))
                            .chain(m.secondary_emails.iter().map(String::as_str))
                            .any(|v| v.to_lowercase().starts_with(&search.query));
                        let gender_matches = filters.genders.is_empty()
                            || m.gender.is_some_and(|g| filters.genders.contains(&g));
                        let year_matches = filters
                            .min_birth_year
                            .is_none_or(|min| m.birth_year.is_some_and(|y| y >= min))
                            && filters
                                .max_birth_year
                                .is_none_or(|max| m.birth_year.is_some_and(|y| y <= max));
                        filters_match && text_matches && gender_matches && year_matches
                    })
                    .collect();

                matching.sort_by_key(|m| std::cmp::Reverse(m.id));
                let matching_total = matching.len() as u64;

                let (page, pages) = search.resolve_page(matching_total);

                let members = matching
                    .into_iter()
                    .skip(((page - 1) * search.page_size()) as usize)
                    .take(search.page_size() as usize)
                    .cloned()
                    .collect();

                Ok(MemberSearchPage {
                    members,
                    total,
                    matching_total,
                    page,
                    pages,
                })
            })
            .await
        }

        async fn create_member(&self, input: CreateMember) -> Result<Member, sqlx::Error> {
            self.with(|members| {
                Ok(Member {
                    id: members.len() as i32 + 1,
                    email: input.email,
                    first_name: input.first_name,
                    last_name: input.last_name,
                    joined_at: input.joined_at.unwrap_or(DateTime::UNIX_EPOCH),
                    discord_id: input.discord_id,
                    discord_username: input.discord_username,
                    linkedin_username: input.linkedin_username,
                    instagram_username: input.instagram_username,
                    career: input.career,
                    company: input.company,
                    industry: input.industry,
                    school: input.school,
                    grad_date: input.grad_date,
                    profile: input.profile,
                    roles: normalize_set(input.roles.unwrap_or_default()),
                    preferred_communications: normalize_set(
                        input.preferred_communications.unwrap_or_default(),
                    ),
                    updated_at: DateTime::UNIX_EPOCH,
                    archived_at: None,
                    secondary_emails: input.secondary_emails.unwrap_or_default(),
                    birth_year: input.birth_year,
                    gender: input.gender,
                })
            })
            .await
        }

        async fn update_member(&self, input: UpdateMember) -> Result<Member, sqlx::Error> {
            self.with(|members| {
                let before = find(members, input.member_id)?;
                input.apply(&before)
            })
            .await
        }

        async fn update_operation(
            &self,
            input: UpdateMember,
        ) -> Result<OperationOutcome, sqlx::Error> {
            self.with(|members| {
                let before = find(members, input.member_id)?;
                let after = input.apply(&before)?;
                Ok(if after == before {
                    OperationOutcome::Unchanged(after)
                } else {
                    OperationOutcome::Updated {
                        before: Box::new(before),
                        after: Box::new(after),
                    }
                })
            })
            .await
        }

        async fn archive_member(&self, member_id: i32) -> Result<Member, sqlx::Error> {
            self.with(|members| archive(members, member_id).map(|(member, _)| member))
                .await
        }

        async fn archive_operation(&self, member_id: i32) -> Result<OperationOutcome, sqlx::Error> {
            self.with(|members| {
                let (member, changed) = archive(members, member_id)?;
                Ok(if changed {
                    OperationOutcome::Archived(member)
                } else {
                    OperationOutcome::Unchanged(member)
                })
            })
            .await
        }

        async fn autocomplete(
            &self,
            field: AutocompleteField,
            query: String,
            limit: i64,
        ) -> Result<Vec<String>, sqlx::Error> {
            self.with(|members| {
                let query = query.to_lowercase();
                let mut counts = BTreeMap::<&str, usize>::new();
                for value in members.iter().filter_map(|member| match field {
                    AutocompleteField::Career => member.career.as_deref(),
                    AutocompleteField::Company => member.company.as_deref(),
                    AutocompleteField::Industry => member.industry.as_deref(),
                    AutocompleteField::School => member
                        .school
                        .as_deref()
                        .filter(|value| !value.trim().is_empty()),
                    AutocompleteField::GradDate => member
                        .grad_date
                        .as_deref()
                        .filter(|value| !value.trim().is_empty()),
                }) {
                    if value.to_lowercase().contains(&query) {
                        *counts.entry(value).or_default() += 1;
                    }
                }

                let mut values: Vec<_> = counts.into_iter().collect();
                values.sort_by(|(a, a_count), (b, b_count)| b_count.cmp(a_count).then(a.cmp(b)));
                Ok(values
                    .into_iter()
                    .take(limit as usize)
                    .map(|(value, _)| value.to_owned())
                    .collect())
            })
            .await
        }
    }
}
