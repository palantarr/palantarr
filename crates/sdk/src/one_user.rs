//! What a plugin that keeps files on this machine for one user remembers:
//! which installation it is, and whose files they are. In its own storage,
//! so it never goes to a server followed.

use serde::{Deserialize, Serialize};

use crate::{
    plugin::{Caller, PluginError},
    runtime::{Expect, Host},
};

const STATE: &str = "state";
const ID: &str = "id";
const FOR: &str = "for";

/// Whom the plugin's files here are for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct For {
    pub id: String,
    pub name: String,
}

impl From<&Caller> for For {
    /// Called by their name, or what they sign in as.
    fn from(c: &Caller) -> For {
        For { id: c.user.clone(), name: if c.name.is_empty() { c.user.clone() } else { c.name.clone() } }
    }
}

impl Host {
    /// This plugin's id for itself on this palantarr, made the first time.
    pub async fn own_id(&self) -> Result<String, PluginError> {
        if let Some(id) = self.store().get::<String>(STATE, ID).await? {
            return Ok(id.value);
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|e| PluginError::Upstream(e.to_string()))?;
        let id = format!("{:032x}", u128::from_be_bytes(bytes));
        match self.store().put(STATE, ID, &id, Expect::Absent).await? {
            Ok(_) => Ok(id),
            Err(_) => Err(PluginError::Upstream("another call began at the same moment: try again".into())),
        }
    }

    /// Whom the files here are for, once someone took them.
    pub async fn whom_for(&self) -> Result<Option<For>, PluginError> {
        Ok(self.store().get::<For>(STATE, FOR).await?.map(|d| d.value))
    }

    /// Takes them for `me`, the first to ask; whose they are, where that's
    /// another.
    pub async fn take_for(&self, me: &For) -> Result<Result<(), For>, PluginError> {
        let taken = match self.whom_for().await? {
            Some(taken) => Some(taken),
            None => match self.store().put(STATE, FOR, me, Expect::Absent).await? {
                Ok(_) => None,
                // Another did at the same moment.
                Err(_) => self.whom_for().await?,
            },
        };
        Ok(match taken {
            Some(whose) if whose.id != me.id => Err(whose),
            _ => Ok(()),
        })
    }

    /// They're no one's, until the next to ask.
    pub async fn leave_for(&self) -> Result<(), PluginError> {
        let _ = self.store().delete(STATE, FOR, Expect::Any).await?;
        Ok(())
    }
}
