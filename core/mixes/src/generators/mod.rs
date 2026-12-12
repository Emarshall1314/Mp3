//! The mixes (docs/AUTO_MIXES.md §4), each a [`Generator`](crate::engine::Generator).

pub mod daypart;
pub mod history;
pub mod rediscover;
pub mod tempo;
pub mod theme;

use crate::engine::Generator;

/// Every mix, in the order Settings and the Mixes section list them.
pub fn all() -> Vec<Box<dyn Generator>> {
    vec![
        Box::new(daypart::Daypart(daypart::Window::Mornings)),
        Box::new(daypart::Daypart(daypart::Window::LateNight)),
        Box::new(tempo::WindDown),
        Box::new(theme::CommonThread),
        Box::new(theme::ColourMix),
        Box::new(theme::CareerRetrospective),
        Box::new(tempo::SteadyTempo),
        Box::new(history::OnThisDay),
        Box::new(history::ThisTimeLastYear),
        Box::new(history::Rising),
        Box::new(history::Fading),
        Box::new(history::ComfortRotation),
        Box::new(history::UnfinishedBusiness),
        Box::new(history::Backlog),
        Box::new(rediscover::ForgottenFavourites),
        Box::new(rediscover::DeepCuts),
    ]
}

/// The generator with this id (or the mix an instance id belongs to).
pub fn by_id(id: &str) -> Option<Box<dyn Generator>> {
    let base = crate::engine::base_id(id);
    all().into_iter().find(|g| g.id() == id || g.id() == base)
}

#[cfg(test)]
mod tests;
