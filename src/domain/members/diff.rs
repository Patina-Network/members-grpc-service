use super::Member;

impl Member {
    pub fn changed_fields(&self, after: &Member) -> Vec<&'static str> {
        macro_rules! changed {
            ($($field:ident),*) => {{
                let Member { id: _, $($field),* } = self;
                [$((stringify!($field), *$field != after.$field)),*]
            }};
        }

        changed!(
            email,
            first_name,
            last_name,
            joined_at,
            discord_id,
            discord_username,
            updated_at,
            archived_at,
            linkedin_username,
            instagram_username,
            career,
            company,
            industry,
            school,
            grad_date,
            profile,
            roles,
            preferred_communications,
            secondary_emails,
            birth_year,
            gender
        )
        .into_iter()
        .filter_map(|(field, changed)| changed.then_some(field))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use crate::domain::members::{CommunicationMethod, Gender, MemberRole};

    use super::*;

    fn stored() -> Member {
        Member {
            id: 1,
            email: "m1@example.org".into(),
            first_name: "First".into(),
            last_name: "Last".into(),
            joined_at: DateTime::UNIX_EPOCH,
            discord_id: None,
            discord_username: None,
            linkedin_username: Some("member-1".into()),
            instagram_username: None,
            career: Some("Engineer".into()),
            company: Some("Google".into()),
            industry: None,
            school: Some("Example University".into()),
            grad_date: Some("Spring 2028".into()),
            profile: Some("notes 1".into()),
            roles: vec![],
            preferred_communications: vec![],
            updated_at: DateTime::UNIX_EPOCH,
            archived_at: None,
            secondary_emails: vec!["m1@secondary.example.org".into()],
            birth_year: Some(2008),
            gender: Some(Gender::Male),
        }
    }

    #[test]
    fn changed_fields_lists_only_differing_fields() {
        let before = Member {
            discord_id: Some("1".into()),
            discord_username: Some("name".into()),
            profile: Some("notes".into()),
            ..stored()
        };

        assert!(before.changed_fields(&before).is_empty());

        let after = Member {
            email: "b@example.org".into(),
            discord_id: None,
            discord_username: None,
            career: Some("Designer".into()),
            profile: None,
            ..before.clone()
        };

        assert_eq!(
            before.changed_fields(&after),
            [
                "email",
                "discord_id",
                "discord_username",
                "career",
                "profile"
            ]
        );
    }

    #[test]
    fn changed_fields_use_a_fixed_order() {
        let before = stored();
        let after = Member {
            id: 99,
            email: "other@example.org".into(),
            first_name: "Other".into(),
            last_name: "Other".into(),
            joined_at: DateTime::UNIX_EPOCH + chrono::Duration::days(1),
            discord_id: Some("2".into()),
            discord_username: Some("other".into()),
            updated_at: DateTime::UNIX_EPOCH + chrono::Duration::days(1),
            archived_at: Some(DateTime::UNIX_EPOCH),
            linkedin_username: None,
            instagram_username: Some("insta".into()),
            career: None,
            company: None,
            industry: Some("Tech".into()),
            school: None,
            grad_date: None,
            profile: None,
            roles: vec![MemberRole::Board],
            preferred_communications: vec![CommunicationMethod::Email],
            secondary_emails: vec![],
            birth_year: Some(2009),
            gender: Some(Gender::Female),
        };

        assert_eq!(
            before.changed_fields(&after),
            [
                "email",
                "first_name",
                "last_name",
                "joined_at",
                "discord_id",
                "discord_username",
                "updated_at",
                "archived_at",
                "linkedin_username",
                "instagram_username",
                "career",
                "company",
                "industry",
                "school",
                "grad_date",
                "profile",
                "roles",
                "preferred_communications",
                "secondary_emails",
                "birth_year",
                "gender"
            ]
        );
    }
}
