//! Who a tracker login stands for among a project's present members, as every step that reads
//! the tracker finds them.

use yw_domain::ids::MemberId;
use yw_domain::member::ExternalLogin;

use crate::records::MemberRecord;

/// The present members of a project by the tracker login each signs in under.
pub(crate) struct Logins(Vec<(ExternalLogin, MemberId)>);

impl Logins {
    /// The logins of the present members among `members`.
    pub(crate) fn of(members: &[MemberRecord]) -> Self {
        Self(
            members
                .iter()
                .filter(|member| member.is_present())
                .filter_map(|member| Some((member.external_login.clone()?, member.id)))
                .collect(),
        )
    }

    /// The present member whose login is `login`: GitHub tells logins apart by their letters,
    /// never by their case.
    pub(crate) fn member(&self, login: &ExternalLogin) -> Option<MemberId> {
        self.0
            .iter()
            .find(|(known, _)| known.is_same_as(login))
            .map(|(_, member)| *member)
    }
}
