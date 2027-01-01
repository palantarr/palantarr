//! Users, recorded as they're seen, and the groups they belong to.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;

use crate::{LAST_SEEN_RESOLUTION, Result, Store};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct UserRecord {
    pub id: String,
    pub name: String,
    #[sqlx(rename = "grp")]
    pub group: String,
    /// How they got their group: `first` (the first user seen), `default`,
    /// or `admin` (an admin set it, before they came or since).
    pub how: String,
    pub first_seen: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
}

/// Someone expected to sign in, and the group they'll join.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct ExpectedUser {
    pub id: String,
    #[sqlx(rename = "grp")]
    pub group: String,
    /// The admin who said so.
    pub added_by: String,
    pub added_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GroupRecord {
    /// Names it everywhere, and never changes.
    pub id: String,
    pub label: String,
    pub builtin: bool,
    /// What an admin chose for it, by name: empty for a built-in group,
    /// whose permissions are the server's.
    pub permissions: Vec<String>,
}

/// A group's row: its permissions as stored.
type GroupRow = (String, String, bool, String);

fn group((id, label, builtin, permissions): GroupRow) -> Result<GroupRecord> {
    Ok(GroupRecord { id, label, builtin, permissions: serde_json::from_str(&permissions)? })
}

/// Why a group change was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupChange {
    NoSuchUser,
    /// They signed in already, so they're no longer expected.
    SeenAlready,
    NoSuchGroup,
    /// It would leave no admin.
    LastAdmin,
    /// Another group is called that, whatever the case.
    NameTaken,
    /// This many users are in it, or expected to join it.
    HasUsers(i64),
    /// What it may do changed since it was read.
    Changed,
}

impl Store {
    /// Records that `id` was seen, and returns them. Someone new joins the
    /// group they're expected in ([`Store::expect_user`]), else
    /// `default_group`, unless `first_is_admin` and nobody has been seen
    /// before: then they're the first admin. One statement, so two people
    /// arriving at once can't both be first. Seen again by the same name
    /// within [`LAST_SEEN_RESOLUTION`], nothing is written.
    pub async fn see_user(
        &self,
        id: &str,
        name: &str,
        first_is_admin: bool,
        default_group: &str,
    ) -> Result<UserRecord> {
        let now = Utc::now();
        if let Some(seen) = self.user(id).await?
            && seen.name == name
            && now - seen.last_seen < LAST_SEEN_RESOLUTION
        {
            return Ok(seen);
        }
        let mut tx = self.write.begin().await?;
        let row = sqlx::query_as(
            "INSERT INTO users (id, name, grp, how, first_seen, last_seen)
             VALUES (?1, ?2,
                     CASE WHEN ?3 AND NOT EXISTS (SELECT 1 FROM users) THEN 'admin'
                          ELSE COALESCE((SELECT grp FROM expected_users WHERE id = ?1), ?4) END,
                     CASE WHEN ?3 AND NOT EXISTS (SELECT 1 FROM users) THEN 'first'
                          WHEN EXISTS (SELECT 1 FROM expected_users WHERE id = ?1) THEN 'admin'
                          ELSE 'default' END,
                     ?5, ?5)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, last_seen = excluded.last_seen
             RETURNING id, name, grp, how, first_seen, last_seen",
        )
        .bind(id)
        .bind(name)
        .bind(first_is_admin)
        .bind(default_group)
        .bind(now)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM expected_users WHERE id = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(row)
    }

    /// Expects `id`, who hasn't signed in, to join `group` when they do, as
    /// the admin `by` says; said again, the group changes.
    pub async fn expect_user(
        &self,
        id: &str,
        group: &str,
        by: &str,
    ) -> Result<std::result::Result<ExpectedUser, GroupChange>> {
        let row: Option<ExpectedUser> = sqlx::query_as(
            "INSERT INTO expected_users (id, grp, added_by, added_at)
             SELECT ?1, ?2, ?3, ?4
             WHERE EXISTS (SELECT 1 FROM groups WHERE id = ?2) AND NOT EXISTS (SELECT 1 FROM users WHERE id = ?1)
             ON CONFLICT (id) DO UPDATE SET grp = excluded.grp, added_by = excluded.added_by
             RETURNING id, grp, added_by, added_at",
        )
        .bind(id)
        .bind(group)
        .bind(by)
        .bind(Utc::now())
        .fetch_optional(&self.write)
        .await?;
        Ok(match row {
            Some(row) => Ok(row),
            None if self.user(id).await?.is_some() => Err(GroupChange::SeenAlready),
            None => Err(GroupChange::NoSuchGroup),
        })
    }

    /// Expects `id` no longer; whether they were.
    pub async fn unexpect_user(&self, id: &str) -> Result<bool> {
        let gone = sqlx::query("DELETE FROM expected_users WHERE id = ?").bind(id).execute(&self.write).await?;
        Ok(gone.rows_affected() == 1)
    }

    /// Everyone expected, by id.
    pub async fn expected_users(&self) -> Result<Vec<ExpectedUser>> {
        Ok(sqlx::query_as("SELECT id, grp, added_by, added_at FROM expected_users ORDER BY id")
            .fetch_all(&self.read)
            .await?)
    }

    pub async fn user(&self, id: &str) -> Result<Option<UserRecord>> {
        Ok(sqlx::query_as("SELECT id, name, grp, how, first_seen, last_seen FROM users WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.read)
            .await?)
    }

    /// Everyone seen, by id.
    pub async fn users(&self) -> Result<Vec<UserRecord>> {
        Ok(sqlx::query_as("SELECT id, name, grp, how, first_seen, last_seen FROM users ORDER BY id")
            .fetch_all(&self.read)
            .await?)
    }

    pub async fn groups(&self) -> Result<Vec<GroupRecord>> {
        let rows: Vec<GroupRow> =
            sqlx::query_as("SELECT id, label, builtin, permissions FROM groups ORDER BY builtin DESC, label, id")
                .fetch_all(&self.read)
                .await?;
        rows.into_iter().map(group).collect()
    }

    pub async fn group(&self, id: &str) -> Result<Option<GroupRecord>> {
        let row: Option<GroupRow> = sqlx::query_as("SELECT id, label, builtin, permissions FROM groups WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.read)
            .await?;
        row.map(group).transpose()
    }

    /// Adds the group `g`, not a built-in one; refused when its label is
    /// another's.
    pub async fn add_group(&self, g: &GroupRecord) -> Result<std::result::Result<(), GroupChange>> {
        let added = sqlx::query(
            "INSERT INTO groups (id, label, builtin, permissions) VALUES (?, ?, 0, ?) ON CONFLICT (label) DO NOTHING",
        )
        .bind(&g.id)
        .bind(&g.label)
        .bind(serde_json::to_string(&g.permissions)?)
        .execute(&self.write)
        .await?;
        Ok(if added.rows_affected() == 1 { Ok(()) } else { Err(GroupChange::NameTaken) })
    }

    /// Changes what `g`'s group is called and may do, unless it's built in;
    /// refused when its label is another's, or it may no longer do what it
    /// did when it was read (`could`).
    pub async fn change_group(
        &self,
        g: &GroupRecord,
        could: &[String],
    ) -> Result<std::result::Result<(), GroupChange>> {
        let changed = sqlx::query(
            "UPDATE groups SET label = ?2, permissions = ?3
             WHERE id = ?1 AND builtin = 0 AND permissions = ?4
               AND NOT EXISTS (SELECT 1 FROM groups WHERE label = ?2 AND id != ?1)",
        )
        .bind(&g.id)
        .bind(&g.label)
        .bind(serde_json::to_string(&g.permissions)?)
        .bind(serde_json::to_string(could)?)
        .execute(&self.write)
        .await?;
        if changed.rows_affected() == 1 {
            return Ok(Ok(()));
        }
        Ok(Err(match self.group(&g.id).await? {
            Some(there) if !there.builtin && there.permissions != could => GroupChange::Changed,
            Some(there) if !there.builtin => GroupChange::NameTaken,
            _ => GroupChange::NoSuchGroup,
        }))
    }

    /// Removes the group `id`, unless it's built in, or anyone is in it or
    /// expected to join it.
    /// Those in `elsewhere` (admins by the deployment, whatever group their
    /// row says) don't count: they're put in `default_group`.
    pub async fn remove_group(
        &self,
        id: &str,
        elsewhere: &[String],
        default_group: &str,
    ) -> Result<std::result::Result<(), GroupChange>> {
        let mut tx = self.write.begin().await?;
        // A write first: a read first would let another writer in between.
        sqlx::query("UPDATE users SET grp = ?1 WHERE grp = ?2 AND id IN (SELECT value FROM json_each(?3))")
            .bind(default_group)
            .bind(id)
            .bind(serde_json::to_string(elsewhere)?)
            .execute(&mut *tx)
            .await?;
        let (users,): (i64,) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM users WHERE grp = ?1) + (SELECT COUNT(*) FROM expected_users WHERE grp = ?1)",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if users > 0 {
            return Ok(Err(GroupChange::HasUsers(users)));
        }
        let gone = sqlx::query("DELETE FROM groups WHERE id = ? AND builtin = 0").bind(id).execute(&mut *tx).await?;
        if gone.rows_affected() == 0 {
            return Ok(Err(GroupChange::NoSuchGroup));
        }
        tx.commit().await?;
        Ok(Ok(()))
    }

    /// Puts `id` in `group`, unless that would leave no admin. One
    /// statement, so two admins demoting each other can't both succeed.
    pub async fn set_group(&self, id: &str, group: &str) -> Result<std::result::Result<UserRecord, GroupChange>> {
        let row: Option<UserRecord> = sqlx::query_as(
            "UPDATE users SET grp = ?1, how = 'admin'
             WHERE id = ?2
               AND EXISTS (SELECT 1 FROM groups WHERE id = ?1)
               AND (?1 = 'admin' OR grp != 'admin' OR (SELECT COUNT(*) FROM users WHERE grp = 'admin') > 1)
             RETURNING id, name, grp, how, first_seen, last_seen",
        )
        .bind(group)
        .bind(id)
        .fetch_optional(&self.write)
        .await?;
        if let Some(r) = row {
            return Ok(Ok(r));
        }
        let why = if self.user(id).await?.is_none() {
            GroupChange::NoSuchUser
        } else if self.group(group).await?.is_none() {
            GroupChange::NoSuchGroup
        } else {
            GroupChange::LastAdmin
        };
        Ok(Err(why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{file_store, hold_the_write_lock, within_a_second};

    #[tokio::test]
    async fn the_first_user_is_admin_and_the_rest_join_the_default() {
        let s = Store::in_memory().await.unwrap();
        let ada = s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        assert_eq!((ada.group.as_str(), ada.how.as_str()), ("admin", "first"));
        let bo = s.see_user("bo@example.com", "bo", true, "user").await.unwrap();
        assert_eq!((bo.group.as_str(), bo.how.as_str()), ("user", "default"));
        // Seeing someone again keeps their group, and notes when.
        let again = s.see_user("ada@example.com", "Ada L", true, "user").await.unwrap();
        assert_eq!((again.group.as_str(), again.name.as_str()), ("admin", "Ada L"));
        assert!(again.last_seen >= ada.last_seen);
        assert_eq!(s.users().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn someone_expected_joins_their_group_once_and_never_after() {
        let s = Store::in_memory().await.unwrap();
        s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        s.expect_user("bo@example.com", "user", "ada@example.com").await.unwrap().unwrap();
        let bo = s.expect_user("bo@example.com", "guest", "ada@example.com").await.unwrap().unwrap();
        assert_eq!((bo.group.as_str(), bo.added_by.as_str()), ("guest", "ada@example.com"), "said again, changed");
        assert_eq!(s.expect_user("cy@example.com", "wizards", "ada").await.unwrap(), Err(GroupChange::NoSuchGroup));
        assert_eq!(s.expect_user("ada@example.com", "guest", "ada").await.unwrap(), Err(GroupChange::SeenAlready));

        let bo = s.see_user("bo@example.com", "bo", true, "user").await.unwrap();
        assert_eq!((bo.group.as_str(), bo.how.as_str()), ("guest", "admin"));
        assert_eq!(s.expected_users().await.unwrap(), [], "no longer expected");
        assert_eq!(s.see_user("cy@example.com", "cy", true, "user").await.unwrap().group, "user", "nobody else is");
    }

    #[tokio::test]
    async fn a_group_someone_is_expected_in_is_kept() {
        let s = Store::in_memory().await.unwrap();
        s.add_group(&family("Family", &["browse"])).await.unwrap().unwrap();
        s.expect_user("bo@example.com", "family-1", "ada").await.unwrap().unwrap();
        assert_eq!(s.remove_group("family-1", &[], "user").await.unwrap(), Err(GroupChange::HasUsers(1)));
        assert!(s.unexpect_user("bo@example.com").await.unwrap());
        assert!(!s.unexpect_user("bo@example.com").await.unwrap());
        assert_eq!(s.remove_group("family-1", &[], "user").await.unwrap(), Ok(()));
    }

    #[tokio::test]
    async fn someone_seen_again_soon_writes_nothing() {
        let (_tmp, s) = file_store().await;
        let ada = s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        let held = hold_the_write_lock(&s).await;
        let again = palantarr_sdk::testing::comes(
            "nothing to write: no wait on the writer",
            s.see_user("ada@example.com", "ada", true, "user"),
        )
        .await;
        assert_eq!(again.unwrap(), ada);
        let renamed = s.see_user("ada@example.com", "Ada L", true, "user");
        assert!(within_a_second(renamed).await.is_none(), "a new name waits its turn to write");
        held.close().await.unwrap();
    }

    #[tokio::test]
    async fn someone_seen_past_the_resolution_is_noted() {
        let s = Store::in_memory().await.unwrap();
        s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        let long_ago = Utc::now() - LAST_SEEN_RESOLUTION * 2;
        sqlx::query("UPDATE users SET last_seen = ?").bind(long_ago).execute(&s.write).await.unwrap();
        let again = s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        assert!(again.last_seen > long_ago + LAST_SEEN_RESOLUTION);
        assert_eq!(s.user("ada@example.com").await.unwrap().unwrap(), again);
    }

    #[tokio::test]
    async fn without_the_first_user_rule_nobody_is_admin_by_arriving() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.see_user("ada@example.com", "ada", false, "user").await.unwrap().group, "user");
    }

    #[tokio::test]
    async fn groups_change_but_never_to_no_admin() {
        let s = Store::in_memory().await.unwrap();
        s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        s.see_user("bo@example.com", "bo", true, "user").await.unwrap();
        assert_eq!(s.set_group("ada@example.com", "user").await.unwrap(), Err(GroupChange::LastAdmin));
        assert_eq!(s.set_group("bo@example.com", "admin").await.unwrap().unwrap().how, "admin");
        assert_eq!(s.set_group("ada@example.com", "guest").await.unwrap().unwrap().group, "guest");
        assert_eq!(s.set_group("nobody", "user").await.unwrap(), Err(GroupChange::NoSuchUser));
        assert_eq!(s.set_group("bo@example.com", "wizards").await.unwrap(), Err(GroupChange::NoSuchGroup));
        let groups: Vec<String> = s.groups().await.unwrap().into_iter().map(|g| g.id).collect();
        assert_eq!(groups, ["admin", "guest", "user"]);
    }

    fn family(label: &str, permissions: &[&str]) -> GroupRecord {
        GroupRecord {
            id: "family-1".into(),
            label: label.into(),
            builtin: false,
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[tokio::test]
    async fn a_group_is_added_changed_and_removed_once_empty() {
        let s = Store::in_memory().await.unwrap();
        s.see_user("ada@example.com", "ada", true, "user").await.unwrap();
        s.see_user("bo@example.com", "bo", true, "user").await.unwrap();
        let made = family("Family", &["browse"]);
        assert_eq!(s.add_group(&made).await.unwrap(), Ok(()));
        assert_eq!(s.group("family-1").await.unwrap(), Some(made));
        let renamed = family("Household", &[]);
        assert_eq!(s.change_group(&renamed, &["browse".into()]).await.unwrap(), Ok(()));
        let stale = s.change_group(&renamed, &["browse".into()]).await.unwrap();
        assert_eq!(stale, Err(GroupChange::Changed), "what it could do was changed since");
        assert_eq!(s.group("family-1").await.unwrap(), Some(renamed));

        s.set_group("bo@example.com", "family-1").await.unwrap().unwrap();
        assert_eq!(s.remove_group("family-1", &[], "user").await.unwrap(), Err(GroupChange::HasUsers(1)));
        assert_eq!(s.user("bo@example.com").await.unwrap().unwrap().group, "family-1");
        // An admin by the deployment holds no group back.
        assert_eq!(s.remove_group("family-1", &["bo@example.com".into()], "user").await.unwrap(), Ok(()));
        assert_eq!(s.user("bo@example.com").await.unwrap().unwrap().group, "user");
        assert_eq!(s.remove_group("family-1", &[], "user").await.unwrap(), Err(GroupChange::NoSuchGroup));
    }

    #[tokio::test]
    async fn a_built_in_group_and_anothers_name_are_left() {
        let s = Store::in_memory().await.unwrap();
        assert_eq!(s.add_group(&family("GUEST", &[])).await.unwrap(), Err(GroupChange::NameTaken));
        assert_eq!(s.add_group(&family("Family", &[])).await.unwrap(), Ok(()));
        assert_eq!(s.change_group(&family("guest", &[]), &[]).await.unwrap(), Err(GroupChange::NameTaken));
        let guest = GroupRecord { id: "guest".into(), ..family("Visitor", &["browse"]) };
        assert_eq!(s.change_group(&guest, &[]).await.unwrap(), Err(GroupChange::NoSuchGroup));
        assert_eq!(s.remove_group("guest", &[], "user").await.unwrap(), Err(GroupChange::NoSuchGroup));
        assert_eq!(s.group("guest").await.unwrap().unwrap().label, "Guest");
    }
}
