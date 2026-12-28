use super::{Member, UpdateMember, normalize_set};

fn set<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

impl UpdateMember {
    pub fn apply(self, before: &Member) -> Result<Member, sqlx::Error> {
        let mut after = before.clone();

        set(&mut after.first_name, self.first_name);
        set(&mut after.last_name, self.last_name);
        set(&mut after.joined_at, self.joined_at);
        set(&mut after.linkedin_username, self.linkedin_username);
        set(&mut after.instagram_username, self.instagram_username);
        set(&mut after.career, self.career);
        set(&mut after.company, self.company);
        set(&mut after.industry, self.industry);
        set(&mut after.school, self.school);
        set(&mut after.grad_date, self.grad_date);
        set(&mut after.profile, self.profile);
        set(&mut after.roles, self.roles.map(normalize_set));
        set(
            &mut after.preferred_communications,
            self.preferred_communications.map(normalize_set),
        );

        let discord_touched = self.discord_id.is_some() || self.discord_username.is_some();
        set(&mut after.discord_id, self.discord_id);
        set(&mut after.discord_username, self.discord_username);
        if discord_touched && after.discord_id.is_some() != after.discord_username.is_some() {
            return Err(sqlx::Error::InvalidArgument(
                "discord_id and discord_username must be set or cleared together".into(),
            ));
        }

        let emails_touched = self.email.is_some() || self.secondary_emails.is_some();
        set(&mut after.email, self.email);
        let stored = &before.secondary_emails;
        set(
            &mut after.secondary_emails,
            self.secondary_emails.filter(|given| {
                given.len() != stored.len() || !given.iter().all(|email| stored.contains(email))
            }),
        );
        if emails_touched && after.secondary_emails.contains(&after.email) {
            return Err(sqlx::Error::InvalidArgument(
                "secondary_emails cannot contain the primary email".into(),
            ));
        }

        set(&mut after.birth_year, self.birth_year);
        set(&mut after.gender, self.gender);

        Ok(after)
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use crate::domain::members::{CommunicationMethod, Gender, MemberRole};

    use super::*;

    fn member(discord: Option<(&str, &str)>) -> Member {
        Member {
            id: 1,
            email: "a@example.org".into(),
            first_name: "First".into(),
            last_name: "Last".into(),
            joined_at: DateTime::UNIX_EPOCH,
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
            roles: vec![],
            preferred_communications: vec![],
            secondary_emails: vec![],
            updated_at: DateTime::UNIX_EPOCH,
            archived_at: None,
            birth_year: None,
            gender: None,
        }
    }

    fn update(
        discord_id: Option<Option<&str>>,
        discord_username: Option<Option<&str>>,
    ) -> UpdateMember {
        UpdateMember {
            member_id: 1,
            email: None,
            first_name: None,
            last_name: None,
            joined_at: None,
            discord_id: discord_id.map(|v| v.map(str::to_owned)),
            discord_username: discord_username.map(|v| v.map(str::to_owned)),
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

    fn discord(member: &Member) -> (Option<&str>, Option<&str>) {
        (
            member.discord_id.as_deref(),
            member.discord_username.as_deref(),
        )
    }

    #[test]
    fn rewriting_stored_values_is_unchanged() {
        let before = member(Some(("1", "name")));
        let rewrite = |email: &str| UpdateMember {
            email: Some(email.into()),
            first_name: Some("First".into()),
            last_name: Some("Last".into()),
            joined_at: Some(DateTime::UNIX_EPOCH),
            ..update(Some(Some("1")), Some(Some("name")))
        };

        assert_eq!(
            rewrite("a@example.org").apply(&before).ok(),
            Some(before.clone())
        );
        assert_ne!(rewrite("b@example.org").apply(&before).ok(), Some(before));
    }

    #[test]
    fn discord_id_and_username_change_together() {
        let linked = member(Some(("1", "name")));
        let unlinked = member(None);

        for (before, input, expected) in [
            (&linked, update(Some(None), Some(None)), (None, None)),
            (
                &linked,
                update(Some(Some("2")), None),
                (Some("2"), Some("name")),
            ),
            (
                &linked,
                update(None, Some(Some("new"))),
                (Some("1"), Some("new")),
            ),
            (
                &unlinked,
                update(Some(Some("2")), Some(Some("n"))),
                (Some("2"), Some("n")),
            ),
        ] {
            assert_eq!(discord(&input.apply(before).unwrap()), expected);
        }

        for (before, input) in [
            (&linked, update(Some(None), None)),
            (&linked, update(None, Some(None))),
            (&linked, update(Some(None), Some(Some("still-here")))),
            (&unlinked, update(None, Some(Some("orphan")))),
            (&unlinked, update(Some(Some("2")), None)),
        ] {
            let error = input.apply(before).unwrap_err();
            assert!(matches!(error, sqlx::Error::InvalidArgument(_)), "{error}");
        }
    }

    #[test]
    fn untouched_discord_does_not_block_other_edits_on_half_set_rows() {
        let mut half_set = member(Some(("1", "name")));
        half_set.discord_username = None;

        let after = UpdateMember {
            first_name: Some("New".into()),
            ..update(None, None)
        }
        .apply(&half_set)
        .unwrap();

        assert_eq!(after.first_name, "New");
        assert_eq!(discord(&after), (Some("1"), None));
    }

    #[test]
    fn optional_fields_set_clear_or_keep_independently() {
        let mut before = member(None);
        before.linkedin_username = Some("old".into());
        before.career = Some("Engineer".into());
        before.company = Some("Google".into());
        before.profile = Some("notes".into());
        before.roles = vec![MemberRole::Mentee, MemberRole::Donor];

        let after = UpdateMember {
            linkedin_username: Some(None),
            instagram_username: Some(Some("insta".into())),
            profile: Some(Some("new notes".into())),
            roles: Some(vec![]),
            ..update(None, None)
        }
        .apply(&before)
        .unwrap();

        assert_eq!(after.linkedin_username, None);
        assert_eq!(after.instagram_username.as_deref(), Some("insta"));
        assert_eq!(after.career.as_deref(), Some("Engineer"));
        assert_eq!(after.company.as_deref(), Some("Google"));
        assert_eq!(after.profile.as_deref(), Some("new notes"));
        assert_eq!(after.roles, []);
    }

    #[test]
    fn secondary_emails_keep_replace_or_clear() {
        let mut before = member(None);
        before.secondary_emails = vec!["old@example.org".into()];

        let apply = |secondary_emails| {
            UpdateMember {
                secondary_emails,
                ..update(None, None)
            }
            .apply(&before)
            .unwrap()
            .secondary_emails
        };

        assert_eq!(apply(None), ["old@example.org"]);
        assert_eq!(
            apply(Some(vec!["new@example.org".into()])),
            ["new@example.org"]
        );
        assert!(apply(Some(vec![])).is_empty());
    }

    #[test]
    fn rewriting_the_same_secondary_emails_is_unchanged() {
        let mut before = member(None);
        before.secondary_emails = vec!["b@example.org".into(), "c@example.org".into()];

        for given in [
            ["b@example.org", "c@example.org"],
            ["c@example.org", "b@example.org"],
        ] {
            let after = UpdateMember {
                secondary_emails: Some(given.map(String::from).to_vec()),
                ..update(None, None)
            }
            .apply(&before)
            .unwrap();

            assert_eq!(after, before);
        }
    }

    #[test]
    fn apply_sets_only_given_fields() {
        let before = member(Some(("1", "name")));
        let later = DateTime::UNIX_EPOCH + chrono::Duration::days(1);

        let after = UpdateMember {
            member_id: 1,
            email: Some("new@example.org".into()),
            first_name: Some("NewFirst".into()),
            last_name: Some("NewLast".into()),
            joined_at: Some(later),
            discord_id: Some(Some("2".into())),
            discord_username: Some(Some("new".into())),
            linkedin_username: Some(Some("li".into())),
            instagram_username: Some(Some("ig".into())),
            career: Some(Some("Engineer".into())),
            company: Some(Some("Google".into())),
            industry: Some(Some("Tech".into())),
            school: Some(Some("School".into())),
            grad_date: Some(Some("2030".into())),
            profile: Some(Some("bio".into())),
            roles: Some(vec![
                MemberRole::Donor,
                MemberRole::Mentor,
                MemberRole::Donor,
            ]),
            preferred_communications: Some(vec![
                CommunicationMethod::LinkedIn,
                CommunicationMethod::Email,
                CommunicationMethod::LinkedIn,
            ]),
            secondary_emails: Some(vec!["s@example.org".into()]),
            birth_year: Some(Some(2008)),
            gender: Some(Some(Gender::Male)),
        }
        .apply(&before)
        .unwrap();

        assert_eq!(
            after,
            Member {
                id: 1,
                email: "new@example.org".into(),
                first_name: "NewFirst".into(),
                last_name: "NewLast".into(),
                joined_at: later,
                discord_id: Some("2".into()),
                discord_username: Some("new".into()),
                linkedin_username: Some("li".into()),
                instagram_username: Some("ig".into()),
                career: Some("Engineer".into()),
                company: Some("Google".into()),
                industry: Some("Tech".into()),
                school: Some("School".into()),
                grad_date: Some("2030".into()),
                profile: Some("bio".into()),
                roles: vec![MemberRole::Mentor, MemberRole::Donor],
                preferred_communications: vec![
                    CommunicationMethod::Email,
                    CommunicationMethod::LinkedIn,
                ],
                secondary_emails: vec!["s@example.org".into()],
                birth_year: Some(2008),
                gender: Some(Gender::Male),
                updated_at: before.updated_at,
                archived_at: before.archived_at,
            }
        );
        assert_eq!(update(None, None).apply(&before).unwrap(), before);
    }

    #[test]
    fn secondary_emails_replaced_unless_reordered() {
        let mut before = member(None);
        before.secondary_emails = vec!["b@example.org".into(), "c@example.org".into()];

        let apply = |given: &[&str]| {
            UpdateMember {
                secondary_emails: Some(given.iter().map(|e| e.to_string()).collect()),
                ..update(None, None)
            }
            .apply(&before)
            .unwrap()
            .secondary_emails
        };

        assert_eq!(
            apply(&["b@example.org", "d@example.org"]),
            ["b@example.org", "d@example.org"]
        );
        assert_eq!(apply(&["c@example.org"]), ["c@example.org"]);
    }

    #[test]
    fn secondary_emails_never_contain_the_primary_email() {
        let stored = |emails: &[&str]| Member {
            secondary_emails: emails.iter().map(|e| e.to_string()).collect(),
            ..member(None)
        };
        let list = |emails: &[&str]| Some(emails.iter().map(|e| e.to_string()).collect());

        for (name, before, input, rejected) in [
            (
                "new primary is already a stored secondary",
                stored(&["b@example.org"]),
                UpdateMember {
                    email: Some("b@example.org".into()),
                    ..update(None, None)
                },
                true,
            ),
            (
                "new list contains the stored primary",
                stored(&[]),
                UpdateMember {
                    secondary_emails: list(&["a@example.org"]),
                    ..update(None, None)
                },
                true,
            ),
            (
                "promote: email leaves the list in the same request",
                stored(&["b@example.org"]),
                UpdateMember {
                    email: Some("b@example.org".into()),
                    secondary_emails: list(&["c@example.org"]),
                    ..update(None, None)
                },
                false,
            ),
            (
                "untouched email and list are not rechecked",
                stored(&["a@example.org"]),
                UpdateMember {
                    first_name: Some("Other".into()),
                    ..update(None, None)
                },
                false,
            ),
        ] {
            assert_eq!(input.apply(&before).is_err(), rejected, "{name}");
        }
    }
}
