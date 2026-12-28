//! The movement after a match: the cover lands on the blank sleeve, rests, and shrinks into its slot on the shelf. It is
//! only a picture above the page. The next file is there already, so nobody waits for it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::motion::Easing;
use gpui_kit::{
    Animation, AnimationExt as _, Bounds, Context, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _,
    Pixels, SharedString, Styled as _, StyledImage as _, Task, Window, canvas, div, img, px,
};
use mm_domain::rows::ImageRef;

use super::page::MatchPage;
use crate::ui::images;
use crate::ui::theme::{Theme, theme};

/// Shares of the time: there, and up to here it rests.
const ARRIVED: f32 = 0.45;
const RESTED: f32 = 0.55;

pub(super) type Spot = Rc<Cell<Bounds<Pixels>>>;

/// Where things were in the last frame.
#[derive(Default)]
pub(super) struct Places {
    pub page: Spot,
    pub sleeve: Spot,
    pub candidates: [Spot; super::candidates::MOST],
    /// The first free slot of the shelf.
    pub slot: Spot,
}

/// Notes where its parent is; the parent must be `relative`.
pub(super) fn note(spot: &Spot) -> impl IntoElement + use<> {
    let spot = Rc::clone(spot);
    canvas(move |bounds, _, _| spot.set(bounds), |_, (), _, _| {}).absolute().inset_0()
}

pub(super) struct Flight {
    /// The slot stays empty until the cover is there.
    pub index: usize,
    number: usize,
    picture: Option<ImageRef>,
    stops: [Bounds<Pixels>; 3],
    _end: Task<()>,
}

impl MatchPage {
    pub(super) fn take_off(&mut self, index: usize, place: usize, picture: Option<ImageRef>, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            return;
        }
        let time = Theme::open_time().mul_f32(1.5);
        let end = cx.spawn(async move |page, cx| {
            cx.background_executor().timer(time).await;
            let _ = page.update(cx, |page, cx| {
                page.flight = None;
                cx.notify();
            });
        });
        let origin = self.places.page.get().origin;
        let stop = |spot: &Spot| {
            let bounds = spot.get();
            Bounds::new(bounds.origin - origin, bounds.size)
        };
        let stops = [stop(&self.places.candidates[place]), stop(&self.places.sleeve), stop(&self.places.slot)];
        self.flights += 1;
        // Another cover may still be on its way; its slot fills at once.
        self.flight = Some(Flight { index, number: self.flights, picture, stops, _end: end });
    }

    pub(super) fn flying(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let flight = self.flight.as_ref()?;
        let theme = theme(cx);
        let picture = flight.picture.and_then(|picture| images::cover(picture, flight.stops[0].size.width, window, cx));
        let stops = flight.stops;
        let time = Theme::open_time().mul_f32(1.5);
        let id = SharedString::from(format!("flight-{}", flight.number));
        Some(
            div()
                .debug_selector(|| "flight".into())
                .absolute()
                .overflow_hidden()
                .rounded(theme.radius_case)
                .bg(theme.colors.sleeve)
                .shadow(theme.shadow_pop.clone())
                .children(picture.map(|picture| img(picture).size_full().object_fit(ObjectFit::Cover)))
                .with_animation(id, Animation::new(time), move |cover, done| {
                    let now = at(&stops, done);
                    cover.left(now.origin.x).top(now.origin.y).w(now.size.width).h(now.size.height)
                }),
        )
    }
}

fn at(stops: &[Bounds<Pixels>; 3], done: f32) -> Bounds<Pixels> {
    let (from, to, share) = if done < ARRIVED {
        (stops[0], stops[1], Easing::EaseOut.sample(done / ARRIVED))
    } else {
        let share = ((done - RESTED) / (1. - RESTED)).max(0.);
        (stops[1], stops[2], Easing::EaseInOut.sample(share))
    };
    let mix = |from: Pixels, to: Pixels| from + (to - from) * share;
    Bounds {
        origin: gpui_kit::point(mix(from.origin.x, to.origin.x), mix(from.origin.y, to.origin.y)),
        size: gpui_kit::size(mix(from.size.width, to.size.width), mix(from.size.height, to.size.height).max(px(1.))),
    }
}
