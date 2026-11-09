//! First-run sample content. Song lyrics are public-domain hymns; the Bible
//! samples are short public-domain excerpts (KJV, WEB) written in two of the
//! supported plain-text layouts so the importers are exercised on first run.

use crate::model::*;

pub fn library() -> Library {
    let mut lib = Library::default();

    let welcome = {
        let id = lib.new_id();
        let slides = vec![
            lib.new_slide("Welcome!", "Slide"),
            lib.new_slide("Coffee & fellowship\nafter the service", "Slide"),
            lib.new_slide("Youth night\nFriday · 7 PM", "Slide"),
            lib.new_slide("Fill in a connect card\nat the welcome desk", "Slide"),
        ];
        Presentation {
            id,
            name: "Welcome & Announcements".into(),
            kind: PresentationKind::Presentation,
            author: String::new(),
            copyright: String::new(),
            style: TextStyle {
                size: 96.0,
                ..TextStyle::default()
            },
            background: Some(Background::Linear {
                a: Rgba::rgb(18, 40, 90),
                b: Rgba::rgb(70, 20, 80),
                angle_deg: 30.0,
            }),
            slides,
            ..Default::default()
        }
    };

    let grace = song(
        &mut lib,
        "Amazing Grace",
        "John Newton (1779) · Public domain",
        &[
            (
                "Verse 1",
                "Amazing grace! How sweet the sound\nThat saved a wretch like me!",
            ),
            (
                "Verse 1",
                "I once was lost, but now am found;\nWas blind, but now I see.",
            ),
            (
                "Verse 2",
                "'Twas grace that taught my heart to fear,\nAnd grace my fears relieved;",
            ),
            (
                "Verse 2",
                "How precious did that grace appear\nThe hour I first believed.",
            ),
            (
                "Verse 3",
                "Through many dangers, toils and snares,\nI have already come;",
            ),
            (
                "Verse 3",
                "'Tis grace hath brought me safe thus far,\nAnd grace will lead me home.",
            ),
            (
                "Verse 4",
                "The Lord has promised good to me,\nHis word my hope secures;",
            ),
            (
                "Verse 4",
                "He will my shield and portion be,\nAs long as life endures.",
            ),
        ],
        Background::Motion {
            a: Rgba::rgb(10, 30, 70),
            b: Rgba::rgb(30, 110, 150),
            speed: 0.35,
        },
    );

    let holy = song(
        &mut lib,
        "Holy, Holy, Holy",
        "Reginald Heber (1826) · Public domain",
        &[
            (
                "Verse 1",
                "Holy, holy, holy! Lord God Almighty!\nEarly in the morning our song shall rise to Thee;",
            ),
            (
                "Verse 1",
                "Holy, holy, holy! merciful and mighty!\nGod in three Persons, blessed Trinity!",
            ),
        ],
        Background::Motion {
            a: Rgba::rgb(40, 10, 60),
            b: Rgba::rgb(150, 60, 110),
            speed: 0.25,
        },
    );

    let sermon = {
        let id = lib.new_id();
        let mut s1 = lib.new_slide("Rooted & Growing", "Title");
        s1.notes = "Open with the story".into();
        let s2 = lib.new_slide("1. Planted by still waters", "Point");
        let s3 = lib.new_slide("2. Fed by the Word", "Point");
        let s4 = lib.new_slide("3. Fruit in every season", "Point");
        Presentation {
            id,
            name: "Sermon — Rooted & Growing".into(),
            kind: PresentationKind::Presentation,
            author: String::new(),
            copyright: String::new(),
            style: TextStyle {
                size: 90.0,
                align: TextAlign::Left,
                ..TextStyle::default()
            },
            background: Some(Background::Radial {
                a: Rgba::rgb(40, 70, 60),
                b: Rgba::rgb(8, 16, 14),
            }),
            slides: vec![s1, s2, s3, s4],
            ..Default::default()
        }
    };

    let playlist = Playlist {
        id: lib.new_id(),
        name: "Sunday Service".into(),
        items: vec![
            PlaylistItem::Header("Pre-service".into()),
            PlaylistItem::Presentation(welcome.id),
            PlaylistItem::Header("Worship".into()),
            PlaylistItem::Presentation(grace.id),
            PlaylistItem::Presentation(holy.id),
            PlaylistItem::Header("Message".into()),
            PlaylistItem::Presentation(sermon.id),
        ],
    };
    let rehearsal = Playlist {
        id: lib.new_id(),
        name: "Midweek Rehearsal".into(),
        items: vec![PlaylistItem::Presentation(grace.id)],
    };

    lib.presentations = vec![welcome, grace, holy, sermon];
    lib.playlists = vec![playlist, rehearsal];

    let media = [
        ("Black", Background::Solid(Rgba::rgb(0, 0, 0))),
        (
            "Midnight",
            Background::Linear {
                a: Rgba::rgb(8, 14, 40),
                b: Rgba::rgb(40, 60, 120),
                angle_deg: 90.0,
            },
        ),
        (
            "Sunrise",
            Background::Linear {
                a: Rgba::rgb(240, 120, 60),
                b: Rgba::rgb(90, 30, 110),
                angle_deg: 70.0,
            },
        ),
        (
            "Forest glow",
            Background::Radial {
                a: Rgba::rgb(40, 110, 80),
                b: Rgba::rgb(5, 20, 15),
            },
        ),
        (
            "Ocean motion",
            Background::Motion {
                a: Rgba::rgb(10, 30, 70),
                b: Rgba::rgb(30, 110, 150),
                speed: 0.35,
            },
        ),
        (
            "Ember motion",
            Background::Motion {
                a: Rgba::rgb(40, 10, 10),
                b: Rgba::rgb(180, 70, 30),
                speed: 0.3,
            },
        ),
        (
            "Violet motion",
            Background::Motion {
                a: Rgba::rgb(40, 10, 60),
                b: Rgba::rgb(150, 60, 110),
                speed: 0.25,
            },
        ),
        ("Slate", Background::Solid(Rgba::rgb(40, 44, 52))),
    ];
    for (name, bg) in media {
        let id = lib.new_id();
        lib.media.push(MediaItem {
            id,
            name: name.into(),
            background: bg,
        });
    }

    let props = [
        (
            "Logo badge",
            PropKind::Logo {
                text: "YOUR LOGO".into(),
            },
            Rgba::rgb(220, 110, 30),
        ),
        (
            "Speaker lower third",
            PropKind::LowerThird {
                title: "Speaker Name".into(),
                subtitle: "Role / Title".into(),
            },
            Rgba::rgb(220, 110, 30),
        ),
        (
            "Live watermark",
            PropKind::Watermark {
                text: "● LIVE".into(),
            },
            Rgba::rgb(255, 255, 255),
        ),
    ];
    for (name, kind, color) in props {
        let id = lib.new_id();
        lib.props.push(Prop {
            id,
            name: name.into(),
            kind,
            color,
        });
    }

    let timers = [
        ("Service countdown", TimerKind::Countdown { secs: 300 }),
        ("Sermon", TimerKind::Countdown { secs: 30 * 60 }),
        (
            "Service start",
            TimerKind::CountdownTo {
                hour: 10,
                minute: 0,
            },
        ),
        ("Elapsed", TimerKind::Elapsed),
    ];
    for (name, kind) in timers {
        let id = lib.new_id();
        lib.timers.push(Timer {
            id,
            name: name.into(),
            kind,
            accumulated: 0.0,
            running_since: None,
        });
    }

    lib.messages = vec![
        "Please silence your phones".into(),
        "Parent of child #12, please come to the nursery".into(),
        "Car with lights on in the parking lot".into(),
    ];
    lib
}

fn song(
    lib: &mut Library,
    name: &str,
    copyright: &str,
    parts: &[(&str, &str)],
    bg: Background,
) -> Presentation {
    let id = lib.new_id();
    let slides = parts.iter().map(|(g, t)| lib.new_slide(t, g)).collect();
    Presentation {
        id,
        name: name.into(),
        kind: PresentationKind::Song,
        author: String::new(),
        copyright: copyright.into(),
        style: TextStyle::default(),
        background: Some(bg),
        slides,
        ..Default::default()
    }
}

/// KJV excerpt in "Book Ch:Vs text" lines.
pub const KJV_SAMPLE: &str = "\
Genesis 1:1 In the beginning God created the heaven and the earth.
Genesis 1:2 And the earth was without form, and void; and darkness was upon the face of the deep. And the Spirit of God moved upon the face of the waters.
Genesis 1:3 And God said, Let there be light: and there was light.
Genesis 1:4 And God saw the light, that it was good: and God divided the light from the darkness.
Genesis 1:5 And God called the light Day, and the darkness he called Night. And the evening and the morning were the first day.
Psalms 23:1 The LORD is my shepherd; I shall not want.
Psalms 23:2 He maketh me to lie down in green pastures: he leadeth me beside the still waters.
Psalms 23:3 He restoreth my soul: he leadeth me in the paths of righteousness for his name's sake.
Psalms 23:4 Yea, though I walk through the valley of the shadow of death, I will fear no evil: for thou art with me; thy rod and thy staff they comfort me.
Psalms 23:5 Thou preparest a table before me in the presence of mine enemies: thou anointest my head with oil; my cup runneth over.
Psalms 23:6 Surely goodness and mercy shall follow me all the days of my life: and I will dwell in the house of the LORD for ever.
John 3:16 For God so loved the world, that he gave his only begotten Son, that whosoever believeth in him should not perish, but have everlasting life.
John 3:17 For God sent not his Son into the world to condemn the world; but that the world through him might be saved.
";

/// WEB excerpt in book / chapter blocks.
pub const WEB_SAMPLE: &str = "\
Genesis
Chapter 1
1 In the beginning, God created the heavens and the earth.
2 The earth was formless and empty. Darkness was on the surface of the deep and God's Spirit was hovering over the surface of the waters.
3 God said, \u{201c}Let there be light,\u{201d} and there was light.

Psalms 23
1 Yahweh is my shepherd; I shall lack nothing.
2 He makes me lie down in green pastures. He leads me beside still waters.
3 He restores my soul. He guides me in the paths of righteousness for his name's sake.
4 Even though I walk through the valley of the shadow of death, I will fear no evil, for you are with me. Your rod and your staff, they comfort me.
5 You prepare a table before me in the presence of my enemies. You anoint my head with oil. My cup runs over.
6 Surely goodness and loving kindness shall follow me all the days of my life, and I will dwell in Yahweh's house forever.

John 3
16 For God so loved the world, that he gave his only born Son, that whoever believes in him should not perish, but have eternal life.
17 For God didn't send his Son into the world to judge the world, but that the world should be saved through him.
";

/// Built-in starter themes (each theme holds several styled slides).
pub fn add_default_themes(lib: &mut Library) {
    let black = Some(Background::Solid(Rgba::rgb(0, 0, 0)));
    let bar = Some(Rgba([0, 0, 0, 230]));
    let lower = [0.04, 0.70, 0.92, 0.22];
    let full = default_box();
    let top = [0.05, 0.05, 0.90, 0.30];
    let st = |size: f32, b: [f32; 4], fill: Option<Rgba>, valign: VAlign, upper: bool| TextStyle {
        size,
        box_rect: b,
        box_fill: fill,
        valign,
        uppercase: upper,
        ..TextStyle::default()
    };
    let themes: [(&str, Option<Background>, Vec<(&str, &str, TextStyle)>); 3] = [
        (
            "Lyrics",
            black.clone(),
            vec![
                ("Centered", "Lyric line one\nLyric line two", st(84.0, full, None, VAlign::Center, false)),
                ("Lower third", "Lyric line one\nLyric line two", st(58.0, lower, bar, VAlign::Center, false)),
                ("Top", "Lyric line one\nLyric line two", st(64.0, top, None, VAlign::Top, false)),
            ],
        ),
        (
            "Scripture",
            Some(Background::Linear { a: Rgba::rgb(14, 20, 34), b: Rgba::rgb(30, 44, 70), angle_deg: 90.0 }),
            vec![
                ("Verse", "Verse text goes here", st(66.0, full, None, VAlign::Center, false)),
                ("Verse bar", "Verse text goes here", st(46.0, [0.04, 0.66, 0.92, 0.26], bar, VAlign::Center, false)),
                ("Emphasis", "Key phrase", st(110.0, [0.08, 0.30, 0.84, 0.40], None, VAlign::Center, true)),
            ],
        ),
        (
            "Announcements",
            Some(Background::Linear { a: Rgba::rgb(18, 40, 90), b: Rgba::rgb(70, 20, 80), angle_deg: 30.0 }),
            vec![
                ("Title", "Title", st(120.0, [0.08, 0.25, 0.84, 0.50], None, VAlign::Center, false)),
                ("Left aligned", "Headline\nDetails", TextStyle { align: TextAlign::Left, ..st(80.0, [0.08, 0.15, 0.84, 0.70], None, VAlign::Top, false) }),
            ],
        ),
    ];
    for (name, bg, slides) in themes {
        let id = lib.new_id();
        let mut out = Vec::new();
        for (sname, text, style) in slides {
            let mut s = lib.new_slide(text, sname);
            s.group_color = Rgba::rgb(90, 90, 100);
            s.style = Some(style);
            out.push(s);
        }
        lib.themes.push(Presentation {
            id,
            name: name.into(),
            kind: PresentationKind::Theme,
            background: bg,
            slides: out,
            ..Default::default()
        });
    }
}
