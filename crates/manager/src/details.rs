//! Kept titles' details: a title a scan identified (the catalogue's ids,
//! no lookup answered) looked up by its ids as a request's is, and what
//! that says kept with it ([`Described::detailed`](crate::Described::detailed)):
//! its tags above all, so the library filters it by them.

use palantarr_sdk::runtime::PluginError;

use crate::{
    Asking, Collection, Requestable,
    catalogue::{ids_question, lookup_ids},
};

impl<T: Requestable + PartialEq> Collection<T> {
    /// Looks up the details of each of `media_type`'s titles kept that
    /// wants them ([`Described::wants_details`](crate::Described::wants_details)),
    /// as the scan's `asking` asks the catalogue (after identifying: what
    /// that left of its calls), and keeps what each lookup answered. Those
    /// it couldn't ask about wait for a later scan, counted in `asking`;
    /// with no catalogue set up to answer, none is asked further, and none
    /// waits.
    pub async fn look_up_details(&self, media_type: &str, asking: &mut Asking) -> Result<(), PluginError> {
        let mut kept = self.list().await?;
        let wanting: Vec<T> = kept.iter().filter(|t| t.about().wants_details()).cloned().collect();
        let (mut looked_up, mut waiting) = (0, 0);
        for mut t in wanting {
            let ids = t.about().external_ids.clone();
            let question = ids_question(media_type, &ids);
            let Some(answer) = asking.answer(question.clone(), lookup_ids(media_type, &ids)).await else {
                waiting += 1;
                continue;
            };
            if !asking.set_up(&question) {
                break;
            }
            looked_up += 1;
            t.about_mut().detailed(answer.as_ref());
            self.keep(&mut kept, t).await?;
        }
        asking.count_lookups(looked_up, waiting);
        Ok(())
    }
}
