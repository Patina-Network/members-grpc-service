mod apply;
mod diff;

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(type_name = "\"MemberRole\"", rename_all = "snake_case")]
pub enum MemberRole {
    Board,
    Mentee,
    Mentor,
    Donor,
    Volunteer,
    Googler,
    RecruitmentLead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(type_name = "communication_method")]
pub enum CommunicationMethod {
    Email,
    PhoneNumber,
    Discord,
    Instagram,
    LinkedIn,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(type_name = "\"Gender\"", rename_all = "snake_case")]
pub enum Gender {
    Male,
    Female,
    NonBinary,
    Other,
}

pub fn normalize_set<T: Ord>(mut values: Vec<T>) -> Vec<T> {
    values.sort_unstable();
    values.dedup();
    values
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub id: i32,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub joined_at: DateTime<Utc>,
    pub discord_id: Option<String>,
    pub discord_username: Option<String>,
    pub linkedin_username: Option<String>,
    pub instagram_username: Option<String>,
    pub career: Option<String>,
    pub company: Option<String>,
    pub industry: Option<String>,
    pub school: Option<String>,
    pub grad_date: Option<String>,
    pub profile: Option<String>,
    pub roles: Vec<MemberRole>,
    pub preferred_communications: Vec<CommunicationMethod>,
    pub secondary_emails: Vec<String>,
    pub updated_at: DateTime<Utc>,
    pub archived_at: Option<DateTime<Utc>>,
    pub birth_year: Option<i32>,
    pub gender: Option<Gender>,
}

pub enum MemberIdentifier {
    Id(i32),
    Email(String),
    DiscordId(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutocompleteField {
    Career,
    Company,
    Industry,
    School,
    GradDate,
}

pub struct CreateMember {
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    pub joined_at: Option<DateTime<Utc>>,
    pub discord_id: Option<String>,
    pub discord_username: Option<String>,
    pub linkedin_username: Option<String>,
    pub instagram_username: Option<String>,
    pub career: Option<String>,
    pub company: Option<String>,
    pub industry: Option<String>,
    pub school: Option<String>,
    pub grad_date: Option<String>,
    pub profile: Option<String>,
    pub roles: Option<Vec<MemberRole>>,
    pub preferred_communications: Option<Vec<CommunicationMethod>>,
    pub secondary_emails: Option<Vec<String>>,
    pub birth_year: Option<i32>,
    pub gender: Option<Gender>,
}

pub struct UpdateMember {
    pub member_id: i32,
    pub email: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub joined_at: Option<DateTime<Utc>>,
    pub discord_id: Option<Option<String>>,
    pub discord_username: Option<Option<String>>,
    pub linkedin_username: Option<Option<String>>,
    pub instagram_username: Option<Option<String>>,
    pub career: Option<Option<String>>,
    pub company: Option<Option<String>>,
    pub industry: Option<Option<String>>,
    pub school: Option<Option<String>>,
    pub grad_date: Option<Option<String>>,
    pub profile: Option<Option<String>>,
    pub roles: Option<Vec<MemberRole>>,
    pub preferred_communications: Option<Vec<CommunicationMethod>>,
    pub secondary_emails: Option<Vec<String>>,
    pub birth_year: Option<Option<i32>>,
    pub gender: Option<Option<Gender>>,
}

#[derive(Clone)]
pub enum OperationOutcome {
    Created(Member),
    Updated {
        before: Box<Member>,
        after: Box<Member>,
    },
    Archived(Member),
    Unchanged(Member),
}

pub enum UpsertWrite {
    Create(CreateMember),
    Update(UpdateMember),
}

impl UpsertWrite {
    /// matches on email.
    /// Discord fields (`discord_id`, `discord_username`) left out of the request keep their stored values.
    pub fn new(member: CreateMember, existing_id: Option<i32>) -> Self {
        let Some(member_id) = existing_id else {
            return Self::Create(member);
        };

        Self::Update(UpdateMember {
            member_id,
            email: Some(member.email),
            first_name: Some(member.first_name),
            last_name: Some(member.last_name),
            joined_at: member.joined_at,
            discord_id: member.discord_id.map(Some),
            discord_username: member.discord_username.map(Some),
            linkedin_username: member.linkedin_username.map(Some),
            instagram_username: member.instagram_username.map(Some),
            career: member.career.map(Some),
            company: member.company.map(Some),
            industry: member.industry.map(Some),
            school: member.school.map(Some),
            grad_date: member.grad_date.map(Some),
            profile: member.profile.map(Some),
            roles: member.roles,
            preferred_communications: member.preferred_communications,
            secondary_emails: member.secondary_emails,
            birth_year: member.birth_year.map(Some),
            gender: member.gender.map(Some),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberFilters {
    pub roles: Vec<MemberRole>,
    pub careers: Vec<String>,
    pub companies: Vec<String>,
    pub industries: Vec<String>,
    pub schools: Vec<String>,
    pub grad_dates: Vec<String>,
    pub genders: Vec<Gender>,
    pub min_birth_year: Option<i32>,
    pub max_birth_year: Option<i32>,
}

pub struct MemberSearch {
    pub query: String,
    pub filters: MemberFilters,
    page: u32,
    page_size: u32,
}

pub struct MemberSearchPage {
    pub members: Vec<Member>,
    pub total: u64,
    pub matching_total: u64,
    pub page: u32,
    pub pages: u64,
}

impl MemberSearch {
    pub fn new(
        query: String,
        filters: MemberFilters,
        page: u32,
        page_size: u32,
    ) -> Result<Self, &'static str> {
        if page == 0 || page_size == 0 {
            return Err("page and page_size must be positive");
        }
        if let (Some(min), Some(max)) = (filters.min_birth_year, filters.max_birth_year)
            && min > max
        {
            return Err("min_birth_year cannot be greater than max_birth_year");
        }
        Ok(Self {
            query,
            filters,
            page,
            page_size,
        })
    }

    pub fn page(&self) -> u32 {
        self.page
    }

    pub fn page_size(&self) -> u32 {
        self.page_size
    }

    /// Returns `(page, pages)` for `matching_total` results. There is always
    /// at least one (possibly empty) page, and a requested page past the end
    /// is clamped to the last page.
    pub fn resolve_page(&self, matching_total: u64) -> (u32, u64) {
        let pages = matching_total.div_ceil(u64::from(self.page_size)).max(1);
        let page = u64::from(self.page).min(pages) as u32;
        (page, pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create(discord: Option<(&str, &str)>) -> CreateMember {
        CreateMember {
            email: "a@example.org".into(),
            first_name: "First".into(),
            last_name: "Last".into(),
            joined_at: None,
            discord_id: discord.map(|(id, _)| id.into()),
            discord_username: discord.map(|(_, name)| name.into()),
            linkedin_username: None,
            instagram_username: None,
            career: None,
            company: None,
            industry: None,
            school: None,
            grad_date: None,
            profile: None,
            roles: None,
            preferred_communications: None,
            secondary_emails: None,
            birth_year: None,
            gender: None,
        }
    }

    #[test]
    fn upsert_creates_new_members_and_updates_existing_ones_by_id() {
        assert!(matches!(
            &UpsertWrite::new(create(None), None),
            UpsertWrite::Create(CreateMember { email, .. }) if email == "a@example.org"
        ));

        assert!(matches!(
            &UpsertWrite::new(create(None), Some(7)),
            UpsertWrite::Update(UpdateMember {
                member_id: 7,
                email: Some(email),
                first_name: Some(first_name),
                last_name: Some(last_name),
                joined_at: None,
                discord_id: None,
                discord_username: None,
                linkedin_username: None,
                instagram_username: None,
                career: None,
                company: None,
                industry: None,
                school: None,
                grad_date: None,
                profile: None,
                roles: None,
                preferred_communications: None,
                secondary_emails: None,
                birth_year: None,
                gender: None,
            }) if email == "a@example.org" && first_name == "First" && last_name == "Last"
        ));

        let with_career = CreateMember {
            career: Some("Engineer".into()),
            ..create(None)
        };
        assert!(matches!(
            &UpsertWrite::new(with_career, Some(7)),
            UpsertWrite::Update(UpdateMember {
                career: Some(Some(career)),
                secondary_emails: None,
                profile: None,
                ..
            }) if career == "Engineer"
        ));

        assert!(matches!(
            &UpsertWrite::new(create(Some(("42", "name"))), Some(7)),
            UpsertWrite::Update(UpdateMember {
                discord_id: Some(Some(id)),
                discord_username: Some(Some(name)),
                ..
            }) if id == "42" && name == "name"
        ));
    }

    #[test]
    fn upsert_only_replaces_secondary_emails_when_given() {
        for given in [vec!["a2@example.org".to_string()], vec![]] {
            let with_emails = CreateMember {
                secondary_emails: Some(given.clone()),
                ..create(None)
            };
            assert!(matches!(
                UpsertWrite::new(with_emails, Some(7)),
                UpsertWrite::Update(UpdateMember {
                    secondary_emails: Some(emails),
                    ..
                }) if emails == given
            ));
        }
        assert!(matches!(
            UpsertWrite::new(create(None), Some(7)),
            UpsertWrite::Update(UpdateMember {
                secondary_emails: None,
                ..
            })
        ));
    }

    #[test]
    fn search_rejects_zero_pagination_values() {
        for (page, page_size) in [(0, 10), (1, 0), (0, 0)] {
            assert!(
                MemberSearch::new(String::new(), MemberFilters::default(), page, page_size)
                    .is_err()
            );
        }
    }

    #[test]
    fn search_resolves_page_within_bounds() {
        for (page, matching_total, expected) in [
            (1, 0, (1, 1)),
            (5, 0, (1, 1)),
            (1, 10, (1, 1)),
            (2, 11, (2, 2)),
            (99, 31, (4, 4)),
        ] {
            let search =
                MemberSearch::new(String::new(), MemberFilters::default(), page, 10).unwrap();
            assert_eq!(search.resolve_page(matching_total), expected);
        }
    }

    #[test]
    fn search_rejects_min_greater_than_max_birth_year() {
        let filters = MemberFilters {
            min_birth_year: Some(2020),
            max_birth_year: Some(2019),
            ..Default::default()
        };
        assert!(MemberSearch::new(String::new(), filters, 1, 10).is_err());
    }
}
