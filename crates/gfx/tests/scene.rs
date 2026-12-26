//! Painting less gives the same picture: windows, menus, panels and the pointer lie over each
//! other by chance, change by chance, and are painted in both ways. The plain way paints
//! everything from the back to the front, all over the screen; the other one paints what was
//! damaged, from where it can be seen on. Every pixel is compared each time.

use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::Color;
use duffos_gfx::controls::panel_over;
use duffos_gfx::damage;
use duffos_gfx::font::Weight;
use duffos_gfx::frame::{self, BUTTONS, Frame, FrameButton, Stand};
use duffos_gfx::glyphs::Glyphs;
use duffos_gfx::icons::{self, Icon};
use duffos_gfx::painter::Painter;
use duffos_gfx::pointer::Pointer;
use duffos_gfx::scene::{self, BackBuffer, Layer};
use duffos_gfx::theme;
use duffos_guard::panel::{Panel, PanelUser, Question};
use duffos_kcore::settings::Backdrop;

/// Numbers that look like chance and are the same each time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % end.max(1) as u64) as i32
    }

    fn one_in(&mut self, times: i32) -> bool {
        self.below(times) == 0
    }

    fn among<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len() as i32) as usize]
    }

    /// A rectangle that may lie partly or wholly beside the screen.
    fn rect(&mut self, screen: Rect, least: i32, most: (i32, i32)) -> Rect {
        let (w, h) = (least + self.below(most.0 - least), least + self.below(most.1 - least));
        Rect::new(self.below(screen.w + w) - w / 2 - 20, self.below(screen.h + h) - h / 2 - 20, w, h)
    }
}

struct Window {
    window: Rect,
    stand: Stand,
    icon: Icon,
    is_focused: bool,
    lit: Option<(FrameButton, bool)>,
    /// What its program shows, which can have another size than there is room for.
    picture: Vec<u32>,
    size: (usize, usize),
}

impl Window {
    fn frame(&self) -> Frame<'_> {
        Frame {
            window: self.window,
            stand: self.stand,
            icon: self.icon,
            title: "Notes about the week",
            is_focused: self.is_focused,
            lit: self.lit,
        }
    }
}

enum Thing {
    Ground(Rect, Color),
    /// The background when a program draws it.
    Backdrop(Rect, Vec<u32>),
    Window(Window),
    /// Where a window would go that is being moved: what is below shines through.
    Outline(Rect),
    Taskbar(Rect),
    /// A menu, a notice, the panel of the sound.
    Plate(Rect),
    Guard(Rect, Box<Panel>),
}

impl Layer for Thing {
    fn reach(&self) -> Rect {
        match self {
            Thing::Window(window) => window.stand.reach(window.window),
            Thing::Plate(rect) => rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)),
            Thing::Ground(rect, _) | Thing::Backdrop(rect, _) | Thing::Outline(rect) => *rect,
            Thing::Taskbar(rect) | Thing::Guard(rect, _) => *rect,
        }
    }

    fn covers(&self) -> Rect {
        match self {
            Thing::Window(window) => window.stand.covers(window.window),
            Thing::Plate(rect) => scene::covered_by_round(*rect, theme::RADIUS_PANEL),
            Thing::Ground(rect, _) | Thing::Backdrop(rect, _) | Thing::Taskbar(rect) => *rect,
            Thing::Guard(rect, panel) if panel.question().is_full() => *rect,
            Thing::Guard(_, panel) => scene::covered_by_round(panel.area(), theme::RADIUS_PANEL),
            Thing::Outline(_) => Rect::default(),
        }
    }

    fn draw(&self, painter: &mut Painter<'_, '_>, part: Rect) {
        let (ox, oy) = painter.origin();
        match self {
            Thing::Ground(rect, color) => painter.fill(*rect, *color),
            Thing::Backdrop(rect, pixels) => {
                let mut pixels = pixels.clone();
                let picture = Canvas::from_slice(&mut pixels, rect.w as usize, rect.h as usize, rect.w as usize);
                painter.canvas().copy_from(&picture, part, part.x - ox, part.y - oy);
            }
            Thing::Window(window) => {
                let mut pixels = window.picture.clone();
                let picture = Canvas::from_slice(&mut pixels, window.size.0, window.size.1, window.size.0);
                window.frame().draw(painter, window.size);
                window.frame().draw_picture(painter, &picture);
            }
            Thing::Outline(rect) => {
                painter.tint(*rect, theme::ACCENT, 60);
                painter.stroke(*rect, theme::RADIUS_PANEL, theme::ACCENT);
            }
            Thing::Taskbar(rect) => {
                painter.fill(*rect, theme::CHROME);
                painter.icon(Icon::Logo, icons::LARGE, rect.x + 8, rect.y + 4, theme::ACCENT);
                painter.bold(rect.x + 48, rect.y + 8, "Menu", theme::TEXT);
            }
            Thing::Plate(rect) => {
                painter.shadow(*rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
                painter.panel(*rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
                painter.round(Rect::new(rect.x + 4, rect.y + 8, rect.w - 8, 24), theme::RADIUS_CONTROL, theme::SELECTION);
                painter.text_fitted(rect.x + 10, rect.y + 12, "Copy the file", rect.w - 20, theme::TEXT, Weight::Regular);
            }
            Thing::Guard(_, panel) => panel.paint(painter, theme::backdrop(Backdrop::default())),
        }
    }
}

/// A desktop of the size of a stamp, on which much happens.
struct Desk {
    chance: Chance,
    screen: Rect,
    things: Vec<Thing>,
    shape: Pointer,
    at: (i32, i32),
}

impl Desk {
    fn new(seed: u64) -> Self {
        let mut chance = Chance(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        // Half of it has room for the buttons of a window.
        let screen = Rect::new(0, 0, 260 + chance.below(140), 140 + chance.below(140));
        let mut desk = Self { chance, screen, things: Vec::new(), shape: Pointer::Arrow, at: (0, 0) };
        desk.things.push(Thing::Ground(screen, theme::backdrop(Backdrop::default())));
        if desk.chance.one_in(2) {
            let pixels = (0..screen.pixels()).map(|_| desk.chance.below(0x100_0000) as u32).collect();
            desk.things.push(Thing::Backdrop(screen, pixels));
        }
        for _ in 0..desk.chance.below(5) {
            let new = desk.window();
            desk.things.push(new);
        }
        desk.things.push(Thing::Taskbar(Rect::new(0, screen.h - 40, screen.w, 40)));
        desk
    }

    fn window(&mut self) -> Thing {
        let (screen, chance) = (self.screen, &mut self.chance);
        let work = Rect::new(0, 0, screen.w, screen.h - 40);
        let stand = chance.among(&[Stand::Loose, Stand::Loose, Stand::Beside, Stand::Full]);
        let window = match stand {
            Stand::Loose => Rect { w: 150 + chance.below(120), ..chance.rect(screen, 50, (260, 220)) },
            Stand::Beside => Rect::new(chance.among(&[0, work.w / 2]), 0, work.w / 2, work.h),
            Stand::Full => work,
        };
        let client = frame::client(window);
        // While its size changes, the picture is still the old one.
        let size = if chance.one_in(4) { (1 + chance.below(260), 1 + chance.below(200)) } else { (client.w, client.h) };
        let size = (size.0.max(1) as usize, size.1.max(1) as usize);
        let picture = (0..size.0 * size.1).map(|_| chance.below(0x100_0000) as u32).collect();
        let mut window = Window { window, stand, icon: Icon::Folder, is_focused: false, lit: None, picture, size };
        self.look(&mut window);
        Thing::Window(window)
    }

    /// Gives a window the keyboard or takes it, and lights up a button.
    fn look(&mut self, window: &mut Window) {
        window.is_focused = self.chance.one_in(2);
        window.lit = self.chance.one_in(2).then(|| (self.chance.among(&BUTTONS), self.chance.one_in(2)));
    }

    /// The panel that asks for a password, over all or over a darkened screen.
    fn guard(&mut self) -> Thing {
        let user = PanelUser { number: 1, name: "Anna".into(), picture: icons::PEOPLE[0], has_password: true };
        let question = if self.chance.one_in(3) {
            Question::Unlock { user }
        } else {
            let (program, reason) = ("Settings".into(), "Change the time".into());
            Question::Elevate { program, reason, who: vec![user], own: true, holds: true }
        };
        Thing::Guard(self.screen, Box::new(Panel::new(question, self.screen, 0)))
    }

    /// Something happens. Returns the parts of the screen that look otherwise for it.
    fn change(&mut self) -> Vec<Rect> {
        let place = self.chance.below(self.things.len() as i32) as usize;
        match self.chance.below(12) {
            0 | 1 => {
                let new = if self.chance.one_in(2) { self.window() } else { Thing::Plate(self.chance.rect(self.screen, 30, (160, 160))) };
                let reach = new.reach();
                self.things.insert(place.max(1), new);
                vec![reach]
            }
            2 if place > 0 => vec![self.things.remove(place).reach()],
            // To the front.
            3 if place > 0 => {
                let thing = self.things.remove(place);
                let reach = thing.reach();
                self.things.push(thing);
                vec![reach]
            }
            4 => {
                let outline = self.chance.rect(self.screen, 40, (200, 160));
                self.things.insert(place.max(1), Thing::Outline(outline));
                vec![outline]
            }
            5 if self.chance.one_in(3) => {
                let guard = self.guard();
                self.things.push(guard);
                vec![self.screen]
            }
            6 | 7 => {
                let Some(Thing::Window(mut window)) = self.take_window(place) else { return Vec::new() };
                let before = window.stand.reach(window.window);
                window.window = window.window.translate(self.chance.below(41) - 20, self.chance.below(41) - 20);
                let after = window.stand.reach(window.window);
                self.things.insert(place, Thing::Window(window));
                vec![before, after]
            }
            8 => {
                let Some(Thing::Window(mut window)) = self.take_window(place) else { return Vec::new() };
                self.look(&mut window);
                let reach = window.stand.reach(window.window);
                self.things.insert(place, Thing::Window(window));
                vec![reach]
            }
            // Its program draws something.
            _ => {
                let Some(Thing::Window(mut window)) = self.take_window(place) else { return Vec::new() };
                let (width, height) = (window.size.0 as i32, window.size.1 as i32);
                let all = Rect::new(0, 0, width, height);
                let mut parts = Vec::new();
                for _ in 0..1 + self.chance.below(4) {
                    let part = self.chance.rect(all, 1, (60, 30)).intersect(&all);
                    let color = self.chance.below(0x100_0000) as u32;
                    for y in part.y..part.bottom() {
                        for x in part.x..part.right() {
                            window.picture[(y * width + x) as usize] = color;
                        }
                    }
                    let client = frame::client(window.window);
                    parts.push(part.translate(client.x, client.y));
                }
                self.things.insert(place, Thing::Window(window));
                // Nobody says that something looks otherwise that nobody can see.
                let mut in_sight = Vec::new();
                for part in parts {
                    damage::seen(part, self.things[place + 1..].iter().map(Thing::covers), &mut |part| in_sight.push(part));
                }
                in_sight
            }
        }
    }

    fn take_window(&mut self, place: usize) -> Option<Thing> {
        matches!(self.things[place], Thing::Window(_)).then(|| self.things.remove(place))
    }

    /// The pointer goes somewhere, often to an edge of the screen or beyond it.
    fn point(&mut self) {
        let (w, h) = (self.screen.w, self.screen.h);
        self.shape = self.chance.among(&Pointer::ALL);
        self.at = (self.chance.below(w), self.chance.below(h));
        if self.chance.one_in(3) {
            self.at.0 = self.chance.among(&[-3, 0, 1, w - 2, w - 1, w]);
        }
        if self.chance.one_in(3) {
            self.at.1 = self.chance.among(&[-3, 0, 1, h - 2, h - 1, h]);
        }
    }

    /// The picture as the plain way paints it.
    fn plain(&self, pixels: &mut [u32]) {
        let (width, height) = (self.screen.w as usize, self.screen.h as usize);
        let mut canvas = Canvas::from_slice(pixels, width, height, width);
        for thing in &self.things {
            thing.draw(&mut Painter::new(&mut canvas), self.screen);
        }
        self.shape.draw(&mut canvas, self.at);
    }
}

/// Goes through desks from number `first` on, so many of them, and returns how many pictures were
/// compared.
fn compare(first: u64, desks: u64) -> usize {
    const STEPS: usize = 24;
    icons::init();
    let glyphs = Glyphs::for_memory(1 << 30);
    let (mut drawn, mut plain) = (0, 0);
    for seed in first..first + desks {
        let mut desk = Desk::new(seed);
        let (width, height) = (desk.screen.w as usize, desk.screen.h as usize);
        let mut back = BackBuffer::new(width, height, 0).unwrap();
        // What the screen shows gets nothing but the parts that are said to be new.
        let mut shown = vec![0u32; width * height];
        let mut expected = vec![0u32; width * height];
        back.add_damage(desk.screen);
        for step in 0..STEPS {
            if step > 0 {
                for _ in 0..desk.chance.below(4) {
                    desk.change().into_iter().for_each(|rect| back.add_damage(rect));
                }
                // Something is painted for nothing.
                if desk.chance.one_in(3) {
                    back.add_damage(desk.chance.rect(desk.screen, 1, (90, 90)));
                }
            }
            if !desk.chance.one_in(3) {
                desk.point();
            }
            let painted = back.paint(&desk.things, desk.shape, desk.at, &glyphs);
            assert!(back.is_up_to_date(desk.shape, desk.at));
            drawn += painted.drawn;
            plain += desk.things.iter().map(|thing| thing.reach().intersect(&desk.screen).pixels()).sum::<u64>();
            let picture = back.picture();
            let mut screen = Canvas::from_slice(&mut shown, width, height, width);
            for part in painted.parts.parts() {
                screen.copy_from(&picture, *part, part.x, part.y);
            }
            desk.plain(&mut expected);
            let expected = Canvas::from_slice(&mut expected, width, height, width);
            assert_eq!(screen.first_difference(&expected), None, "desk {seed}, step {step}: the first pixel that is wrong");
        }
    }
    assert!(drawn < plain / 2, "{drawn} pixels drawn, {plain} the plain way");
    desks as usize * STEPS
}

#[test]
fn painting_less_gives_the_same_picture() {
    assert!(compare(1, 800) >= 19_000);
}

/// The same with other desks, and with many more of them.
#[test]
#[ignore = "takes some minutes"]
fn painting_less_gives_the_same_picture_for_long() {
    assert!(compare(1_000_000, 40_000) >= 960_000);
}

/// What the picture of a window hides is left out when its frame is drawn, and nothing else is.
#[test]
fn a_frame_is_whole_around_every_picture() {
    icons::init();
    let mut chance = Chance(7);
    let screen = Rect::new(0, 0, 340, 240);
    for _ in 0..600 {
        let stand = chance.among(&[Stand::Loose, Stand::Beside, Stand::Full]);
        let window = Rect { w: 150 + chance.below(160), ..chance.rect(screen, 60, (300, 220)) };
        let client = frame::client(window);
        let size = chance.among(&[(client.w, client.h), (client.w, client.h / 2 + 1), (client.w / 2, client.h), (400, 300)]);
        let size = (size.0 as usize, size.1 as usize);
        let lit = chance.one_in(2).then(|| (chance.among(&BUTTONS), chance.one_in(2)));
        let frame = Frame { window, stand, icon: Icon::Folder, title: "Notes", is_focused: chance.one_in(2), lit };
        let ground: Vec<u32> = (0..screen.pixels()).map(|_| chance.below(0x100_0000) as u32).collect();
        let mut picture: Vec<u32> = (0..size.0 * size.1).map(|_| chance.below(0x100_0000) as u32).collect();
        // Drawn around the picture, and for a picture that hides nothing.
        let [around, whole] = [size, (0, 0)].map(|hides| {
            let mut pixels = ground.clone();
            let mut canvas = Canvas::from_slice(&mut pixels, screen.w as usize, screen.h as usize, screen.w as usize);
            let mut painter = Painter::new(&mut canvas);
            frame.draw(&mut painter, hides);
            frame.draw_picture(&mut painter, &Canvas::from_slice(&mut picture, size.0, size.1, size.0));
            pixels
        });
        assert!(around == whole, "{stand:?} {window:?} {size:?}");
    }
}

/// What a window hides needs no painting, and what is painted is as much as can be seen.
#[test]
fn what_is_hidden_is_not_painted() {
    icons::init();
    let screen = Rect::new(0, 0, 1280, 800);
    let window = |window: Rect| {
        let client = frame::client(window);
        let size = (client.w as usize, client.h as usize);
        let picture = vec![7; size.0 * size.1];
        Thing::Window(Window { window, stand: Stand::Loose, icon: Icon::Folder, is_focused: true, lit: None, picture, size })
    };
    let ground = || Thing::Ground(screen, theme::backdrop(Backdrop::default()));
    let taskbar = || Thing::Taskbar(Rect::new(0, 760, 1280, 40));
    let things = [ground(), window(Rect::new(50, 40, 800, 600)), window(Rect::new(60, 50, 700, 500)), taskbar()];
    let mut pixels = vec![0; 1280 * 800];
    let mut canvas = Canvas::from_slice(&mut pixels, 1280, 800, 1280);
    // A letter in the window in front.
    assert_eq!(scene::paint(&things, &mut canvas, Rect::new(200, 200, 8, 16)), 128);
    // Its whole picture.
    let client = frame::client(Rect::new(60, 50, 700, 500));
    assert_eq!(scene::paint(&things, &mut canvas, client.inset(8)), client.inset(8).pixels());
    // All of the screen: little more than it has pixels.
    let all = scene::paint(&things, &mut canvas, screen);
    assert!((screen.pixels()..screen.pixels() * 6 / 5).contains(&all), "{all}");
}

/// The panel over a darkened screen shows what is below it, which must be there then.
#[test]
fn a_question_leaves_what_is_behind_it() {
    let screen = Rect::new(0, 0, 640, 480);
    let mut pixels = vec![0; 640 * 480];
    let mut canvas = Canvas::from_slice(&mut pixels, 640, 480, 640);
    struct Question(Rect);
    impl Layer for Question {
        fn reach(&self) -> Rect {
            Rect::new(0, 0, 640, 480)
        }
        fn covers(&self) -> Rect {
            scene::covered_by_round(self.0, theme::RADIUS_PANEL)
        }
        fn draw(&self, painter: &mut Painter<'_, '_>, _: Rect) {
            if self.0.is_empty() {
                painter.fill(self.reach(), Color::hex(0x0050_A0F0));
            } else {
                panel_over(painter, self.reach(), self.0);
            }
        }
    }
    let layers = [Question(Rect::default()), Question(Rect::new(200, 100, 200, 200))];
    // The lowest one covers all, which it does not say: it is taken for the lowest all the same.
    let drawn = scene::paint(&layers, &mut canvas, screen);
    assert_eq!(drawn, 2 * screen.pixels() - Rect::new(200, 108, 200, 184).pixels());
    assert_eq!(pixels[640 * 200 + 300], theme::SURFACE.to_native());
    assert_ne!(pixels[0], pixels[640 * 200 + 300]);
}
