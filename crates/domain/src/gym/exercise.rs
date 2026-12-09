//! The exercise vocabulary. Ours, not any source's (§ 8).
//!
//! Partitioned by measure, and that is the whole of the partition: an
//! exercise's measure is fixed by which vocabulary it belongs to, so a set and
//! its exercise cannot disagree and nothing needs validating. An arbitrary
//! instance is valid by construction.
//!
//! **Identity is one level.** A set belongs to an exercise and that is the
//! whole of it. The alternative — a movement with variants, so a front squat is
//! the front variant of a squat — fails because variants are not independent of
//! movements: `Front`, `Back` and `Zercher` mean nothing applied to a pull-up,
//! so a shared variant vocabulary makes illegal pairs constructible.
//!
//! **The grouping this note said would arrive is [`Movement`], and it does not
//! move identity.** A key is still an exercise and still keeps its
//! conventional name; the movement is declared beside it and only asserts what
//! is true. The operator, 2026-09-29, on why the two coexist: *"on the one
//! hand, RDLs and conventional deadlifts are different exercises, while, on the
//! other hand, they are both deadlift variants"*. Both, because they answer
//! different questions.
//!
//! **A [`Description`] is what a source reaches when it names a movement and
//! no exercise**, which is Garmin's bare `ROW`. It is not a second kind of
//! identity and never becomes an exercise: it describes without defining, so
//! `row (barbell)` is not `bent-over-row-barbell`.
//!
//! **Laterality is not a field.** A suitcase carry is the single-arm farmer's
//! carry; naming absorbs it, and an attribute schema would not have absorbed
//! the safety bar or the Zercher case.
//!
//! **The implement is a field, and it was not always.** It carried no weight
//! while nothing consumed it, and the argument then was that naming absorbs it
//! too. That argument was false and the vocabulary shows it: seventy of the
//! keys below name no implement at all, so `goblet-squat` being a dumbbell and
//! `chest-dip` being bodyweight was nowhere written down. What made it matter
//! is that the loading increment is a property of the implement — a dumbbell
//! rack does not move in 2.5kg steps — so a prescription that progresses a
//! dumbbell by a barbell's plate lands on a weight that does not exist.
//!
//! It is declared per exercise on the same line as the key, so it cannot drift,
//! and it is a total function *over* identity rather than an axis *of* it. That
//! distinction is what keeps the objection above intact: were identity a
//! `(movement, implement)` pair, `pull-up × barbell` and `pogo × machine` would
//! be constructible. Here nothing exists that was not declared. Grouping the
//! implements of one movement — a barbell and a dumbbell preacher curl — is
//! still the relation this note has always said it was, and is not yet needed.
//! When it arrives it asserts "same movement" and nothing more: § 8 makes
//! assistance a property of a pull-up because assisted and unassisted share a
//! load axis, and a 30kg barbell curl and a 30kg dumbbell curl do not.
//!
//! **What is here is what has been needed so far, not what exists.** 178 are
//! declared, and they began as the 128 covering the 134 templates one source
//! had served. A new source, or programming that introduces a movement nobody
//! has recorded yet, adds members. Nothing about the vocabulary is closed, and
//! an exercise is added here before anything can map onto it.
//!
//! Some have served nothing yet, which is that sentence doing what it says
//! rather than a gap: four movements the operator had been logging under a
//! stand-in, and three the autumn block's slots name — a barbell bench press, a
//! barbell skullcrusher and a barbell Bulgarian split squat. An exercise exists
//! here before it can be prescribed, and it is prescribed before it can have
//! been performed.
//!
//! Fourteen more arrived with the operator's historical spreadsheets (#274),
//! which is the second source the sentence above expected: a hip thrust, a face
//! pull, two calf raises and ten others that Hevy never served. Their names are
//! the operator's, settled with him on 2026-09-27.
//!
//! Twenty-five more arrived with Beyond The White Board (#285), the gym's own
//! log, whose names are the more accurate record of what the class did
//! (operator, 2026-09-28). Two implements arrived with them: a sandbag and a
//! medicine ball.
//!
//! **The keys stopped being Hevy's on 2026-09-29 (#305).** Until then they were
//! its template titles kebab-cased, which is why
//! `single-arm-tricep-extension-dumbbell` carried Hevy's singular "Tricep"
//! where every neighbour had "Triceps" — inherited rather than chosen, and the
//! clearest evidence the target was not ours. Seven were renamed to say what
//! they mean, and each is a migration over the six columns that hold a key:
//!
//! - `squat-barbell` and `front-squat` became `back-squat-barbell` and
//!   `front-squat-barbell`, which is what the operator writes (#93).
//! - **Every triceps extension is overhead**, so all three now say so:
//!   `triceps-extension-cable` and `single-arm-tricep-extension-dumbbell`
//!   became `single-arm-overhead-triceps-extension-cable` and
//!   `single-arm-overhead-triceps-extension-dumbbell`, and
//!   `triceps-extension-barbell` became `overhead-triceps-extension-barbell`.
//!   The first also never said it meant the single-arm movement, which was
//!   #300's third fault. What separates the family's members is laterality and
//!   implement, and the names now show only that.
//! - `single-arm-lateral-raise-cable` became `lean-away-lateral-raise-cable`.
//!   The operator: *"I've been doing Lean-Away Cable Lateral Raises"*, and the
//!   lean is what performing them one at a time buys — the resistance profile
//!   changes because you can lean away from the stack. The old name stated
//!   laterality, which a lateral raise always has.
//! - `lu-raise` became `overhead-lateral-raise`. The operator, 2026-09-29: *"Lu
//!   Raises and overhead lateral raises are the same thing, but Lu Raises are
//!   done with Plates because Lu does them with plates."* It was the only key in
//!   the vocabulary named after a person, and the plate is incidental to the
//!   movement, so it stays the implement and leaves the name.
//!
//! **A pushdown is not an extension**, and they are separate movements rather
//! than two keys in one family. The operator, 2026-09-29: *"the important thing
//! is whether the long head is lengthened or not in the stretch position."* One
//! of the triceps heads crosses the shoulder, so an overhead extension
//! lengthens it and a pushdown, performed with the elbows at the side, does
//! not. Nothing could record a pushdown until `triceps-pushdown-cable` arrived,
//! and six sets were filed as overhead extensions.
//!
//! Nine more arrived that no source could name. A `triceps-dip`, performed
//! upright, which the operator distinguishes from the angled `chest-dip` —
//! *"a dip isn't a triceps extension, it's a dip"*. And eight he named on
//! 2026-09-29 so the watch's own terms had somewhere to land: a `warm-up`,
//! which is an unspecified amount of warming up exactly as `stretching` is an
//! unspecified amount of stretching; `plank-with-oblique-crunch` and
//! `bridge-with-leg-extension`, compound bodyweight movements in their own
//! right; a `handstand-push-up`; a `jump-lunge`, whose source term says
//! "alternating" redundantly, because a lunge is performed by each leg
//! independently and alternating is a prescription rather than a different
//! movement; a `pullover-barbell`, which is the straight-arm pulldown performed
//! lying on a bench and declares that movement — the bar is irrelevant, since
//! dumbbells load it the same way; and `single-leg-deadlift-barbell` and
//! `straight-leg-deadlift-barbell`.
//!
//! A source's own words never change: Hevy's `Overhead Plate Raise`, BTWB's
//! `Lu Raise` and a spreadsheet's `pushdown` all still map, onto keys that now
//! say what they are.
//!
//! The six fewer than 134 are collapses, and they are all the same collapse: a
//! variant that differs only in how the movement is loaded is not a different
//! movement. Assisted and unassisted are one exercise, weighted and unweighted
//! are one exercise, and `Overhead Squat` happens to have two template ids.
//!
//! Each variant carries a stable text key, which is what the store writes and
//! reads back. Renaming a variant without changing its key is free; changing a
//! key is a migration.

use std::fmt;

/// Why an exercise could not be read back.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{value:?} does not name an exercise in the vocabulary")]
pub struct UnknownExercise {
    value: String,
}

impl UnknownExercise {
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// What an exercise is loaded with.
///
/// The vocabulary of equipment, not of movements. Its reason to exist is that
/// the loading increment is a fact about equipment (§ 14): a barbell moves in
/// plates, a dumbbell rack in whole kilos, and a prescription that confuses
/// them asks for a weight the gym does not have.
///
/// `Bodyweight` is a member rather than an absence. A dip and a pull-up are
/// loaded — by the lifter — and both take added or assisting load on the same
/// axis, which is § 8's rule and the reason there is no `None` here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Implement {
    Barbell,
    Dumbbell,
    Kettlebell,
    Cable,
    Machine,
    Band,
    Plate,
    Sled,
    Sandbag,
    MedicineBall,
    Bodyweight,
}

impl Implement {
    /// Every member, in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Barbell,
        Self::Dumbbell,
        Self::Kettlebell,
        Self::Cable,
        Self::Machine,
        Self::Band,
        Self::Plate,
        Self::Sled,
        Self::Sandbag,
        Self::MedicineBall,
        Self::Bodyweight,
    ];

    /// The stable key. Persisted and authored.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Barbell => "barbell",
            Self::Dumbbell => "dumbbell",
            Self::Kettlebell => "kettlebell",
            Self::Cable => "cable",
            Self::Machine => "machine",
            Self::Band => "band",
            Self::Plate => "plate",
            Self::Sled => "sled",
            Self::Sandbag => "sandbag",
            Self::MedicineBall => "medicine-ball",
            Self::Bodyweight => "bodyweight",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{value:?} does not name an implement")]
pub struct UnknownImplement {
    value: String,
}

impl TryFrom<String> for Implement {
    type Error = UnknownImplement;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::ALL
            .iter()
            .find(|implement| implement.as_str() == value)
            .copied()
            .ok_or(UnknownImplement { value })
    }
}

impl fmt::Display for Implement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

crate::newtype::from_str_via_string!(Implement, UnknownImplement);

/// Why a movement could not be read back.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{value:?} does not name a movement in the vocabulary")]
pub struct UnknownMovement {
    value: String,
}

impl UnknownMovement {
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// Declare an enum whose members are a key and nothing else.
///
/// What [`vocabulary`] does without the columns an exercise carries, and for
/// the same reason: the variant and its key are written once so the two cannot
/// drift.
macro_rules! keyed {
    ($(#[$meta:meta])* $name:ident, $error:ident { $($variant:ident => $key:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            /// Every member, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The stable key. Persisted, so it outlives a rename.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $key,)+
                }
            }
        }

        impl TryFrom<String> for $name {
            type Error = $error;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                match value.as_str() {
                    $($key => Ok(Self::$variant),)+
                    _ => Err($error { value }),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        crate::newtype::from_str_via_string!($name, $error);
    };
}

keyed! {
    /// The movement a set was of, which is what several exercises can share.
    ///
    /// **A grouping declared beside the key, not a level of identity.** A key is
    /// an exercise and keeps its conventional name; this says which movement
    /// that exercise is one of. The operator, 2026-09-29, on why both are true
    /// at once:
    ///
    /// > on the one hand, RDLs and conventional deadlifts are different
    /// > exercises, while, on the other hand, they are both deadlift variants
    ///
    /// So `romanian-deadlift-barbell` and `deadlift-barbell` are two exercises
    /// with two keys, and they answer `deadlift` to a different question. Two
    /// keys collapse only when they name the same exercise — assisted and
    /// unassisted pull-ups — which is § 8 and has nothing to do with this.
    ///
    /// **It exists because a source can state this much and no more.** Garmin
    /// serves 285 active sets on a bare category — `ROW`, `CURL`,
    /// `TRICEPS_EXTENSION`, `CALF_RAISE`, `LEG_RAISE`, `LATERAL_RAISE` — and
    /// every member of those families names an implement or a posture, so a
    /// flat vocabulary had nothing to place them on and refused all 285. What
    /// the watch stated is the movement, and this is the thing it stated.
    ///
    /// **Total over the vocabulary, and declared rather than derived.** Every
    /// key answers, on the same line as its key and its implement, so adding an
    /// exercise without saying which movement it is is a compile error. There is
    /// no criterion generating the answers: the operator, 2026-09-29, ruled that
    /// taxonomies built on resistance profile, lengthened against shortened
    /// position, isolation or plane of movement have all been tried and always
    /// found exceptions, and that some distinctions are tradition with nothing
    /// behind them.
    ///
    /// **Thirty-eight of the seventy-eight hold one key**, which is not waste.
    /// A movement with one member still says what an under-specified source
    /// term resolves to, and the families that do the work — `squat` with
    /// twelve keys, `row` with ten, `curl` with nine — are the same ones the
    /// watch's bare categories land on.
    ///
    /// The list is the operator's, settled on 2026-09-29 by correcting a draft:
    /// a renegade row is not a row but *"a thing in itself, like clean and jerk
    /// or clean and press"*, scapular pull-ups are not pull-ups but *"just the
    /// initial scapular shrug"*, toes to bar are not leg raises being *"a more
    /// dynamic movement"*, and a clean and jerk is not a clean and press. He
    /// named `curl` rather than `bicep-curl` because it is *"the conventional
    /// name for any movement that involves isolated elbow flexion"*, which is
    /// also what settles the hammer curl.
    ///
    /// Three names here are an agent's rather than his and are open on #305:
    /// `scapular-control`, `snatch-complex` and `serratus-activation`. Four more
    /// — the stretches — borrow names from the `SlotId` vocabulary, and whether
    /// a prescription slot and a movement may share a name has not been put to
    /// him.
    Movement, UnknownMovement {
        AbWheel => "ab-wheel",
        AirBike => "air-bike",
        BackExtension => "back-extension",
        BenchPress => "bench-press",
        BirdDog => "bird-dog",
        BoxJump => "box-jump",
        BridgeWithLegExtension => "bridge-with-leg-extension",
        BroadJump => "broad-jump",
        Burpee => "burpee",
        CalfRaise => "calf-raise",
        Carry => "carry",
        Clean => "clean",
        CleanAndJerk => "clean-and-jerk",
        CleanAndPress => "clean-and-press",
        Crunch => "crunch",
        Curl => "curl",
        DeadBug => "dead-bug",
        DeadHang => "dead-hang",
        Deadlift => "deadlift",
        DevilPress => "devil-press",
        Dip => "dip",
        FacePull => "face-pull",
        ForearmRotation => "forearm-rotation",
        FrontLeverRaise => "front-lever-raise",
        FrontRaise => "front-raise",
        GoodMorning => "good-morning",
        GroinStretch => "groin-stretch",
        HamstringStretch => "hamstring-stretch",
        HandstandHold => "handstand-hold",
        HandstandPushUp => "handstand-push-up",
        HandstandShoulderTap => "handstand-shoulder-tap",
        HighPull => "high-pull",
        HipExternalRotatorStretch => "hip-external-rotator-stretch",
        HipFlexorStretch => "hip-flexor-stretch",
        HipThrust => "hip-thrust",
        JumpLunge => "jump-lunge",
        JumpRope => "jump-rope",
        JumpSquat => "jump-squat",
        KettlebellSwing => "kettlebell-swing",
        LSit => "l-sit",
        LatPulldown => "lat-pulldown",
        LateralRaise => "lateral-raise",
        LegCurl => "leg-curl",
        LegExtension => "leg-extension",
        LegPress => "leg-press",
        LegRaise => "leg-raise",
        Lunge => "lunge",
        OverheadPress => "overhead-press",
        PecFly => "pec-fly",
        PikeCompression => "pike-compression",
        PlankWithObliqueCrunch => "plank-with-oblique-crunch",
        Pogo => "pogo",
        PullUp => "pull-up",
        PushPress => "push-press",
        PushUp => "push-up",
        RearDeltRaise => "rear-delt-raise",
        RenegadeRow => "renegade-row",
        RomanianDeadlift => "romanian-deadlift",
        Row => "row",
        Running => "running",
        SandbagToShoulder => "sandbag-to-shoulder",
        ScapularControl => "scapular-control",
        SerratusActivation => "serratus-activation",
        ShoulderRotation => "shoulder-rotation",
        ShoulderStretch => "shoulder-stretch",
        Shrug => "shrug",
        SitUp => "sit-up",
        SkiErg => "ski-erg",
        SledPush => "sled-push",
        Snatch => "snatch",
        SnatchComplex => "snatch-complex",
        Squat => "squat",
        StepUp => "step-up",
        StraightArmPulldown => "straight-arm-pulldown",
        Stretching => "stretching",
        Thruster => "thruster",
        ToesToBar => "toes-to-bar",
        TricepsExtension => "triceps-extension",
        TricepsPushdown => "triceps-pushdown",
        TrunkRotation => "trunk-rotation",
        WallBall => "wall-ball",
        WallClimb => "wall-climb",
        WarmUp => "warm-up",
        WristExtension => "wrist-extension",
        WristFlexion => "wrist-flexion",
    }
}

/// Declare one vocabulary.
///
/// The variant and its key are written once, on one line, so the two cannot
/// drift apart — which they would if `as_str` and `TryFrom` were two match
/// blocks of 119 arms each.
macro_rules! vocabulary {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $key:literal, $implement:ident, $movement:ident, $label:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($variant,)+
        }

        impl $name {
            /// Every member, in declaration order. What a property test
            /// enumerates and what proves the keys are distinct.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The stable key. Persisted, so it outlives a rename.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $key,)+
                }
            }

            /// The name a person would write: `Back Squat (Barbell)` where the
            /// key is `back-squat-barbell`.
            ///
            /// For reading, never for storing — `as_str` is what is persisted
            /// and compared, and this can be reworded without a migration.
            /// Total, and declared on the same line as the key, so adding an
            /// exercise without saying what it is called is a compile error.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }

            /// What this exercise is loaded with.
            ///
            /// Total, and declared on the same line as the key so the two
            /// cannot drift. Adding an exercise without naming its implement
            /// is a compile error, which is the point: the name does not carry
            /// it — seventy of the keys here mention no implement at all.
            pub const fn implement(self) -> Implement {
                match self {
                    $(Self::$variant => Implement::$implement,)+
                }
            }

            /// Which movement this exercise is one of.
            ///
            /// Total, and declared on the same line as the key and the
            /// implement so the three cannot drift. It is a grouping over
            /// identity rather than a level of it: see [`Movement`].
            pub const fn movement(self) -> Movement {
                match self {
                    $(Self::$variant => Movement::$movement,)+
                }
            }
        }

        impl TryFrom<String> for $name {
            type Error = UnknownExercise;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                match value.as_str() {
                    $($key => Ok(Self::$variant),)+
                    _ => Err(UnknownExercise { value }),
                }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        crate::newtype::from_str_via_string!($name, UnknownExercise);
    };
}

vocabulary! {
    /// Exercises counted in repetitions. Most of them.
    RepsExercise {
        AbWheel => "ab-wheel", Bodyweight, AbWheel, "Ab Wheel",
        AboveAndBelowTheKneePauseSnatch => "above-and-below-the-knee-pause-snatch", Barbell, Snatch, "Above and Below the Knee Pause Snatch (Barbell)",
        BackExtensionHyperextension => "back-extension-hyperextension", Bodyweight, BackExtension, "Back Extension (Hyperextension Bench)",
        BackExtensionMachine => "back-extension-machine", Machine, BackExtension, "Back Extension (Machine)",
        BackSquatBarbell => "back-squat-barbell", Barbell, Squat, "Back Squat (Barbell)",
        BackSquatWithSnatchPushPress => "back-squat-with-snatch-push-press", Barbell, SnatchComplex, "Back Squat with Snatch Push Press (Barbell)",
        BandPullaparts => "band-pullaparts", Band, ScapularControl, "Band Pull-Apart",
        BandedScapulaProtraction => "banded-scapula-protraction", Band, ScapularControl, "Banded Scapula Protraction",
        BatWings => "bat-wings", Bodyweight, ScapularControl, "Bat Wings",
        BehindTheBackCurlCable => "behind-the-back-curl-cable", Cable, Curl, "Behind the Back Curl (Cable)",
        BehindTheBackWristCurlBarbell => "behind-the-back-wrist-curl-barbell", Barbell, WristFlexion, "Behind the Back Wrist Curl (Barbell)",
        BenchPressBarbell => "bench-press-barbell", Barbell, BenchPress, "Bench Press (Barbell)",
        BentOverCableChop => "bent-over-cable-chop", Cable, TrunkRotation, "Bent Over Cable Chop",
        BentOverRowBarbell => "bent-over-row-barbell", Barbell, Row, "Bent Over Row (Barbell)",
        BicepCurlBarbell => "bicep-curl-barbell", Barbell, Curl, "Bicep Curl (Barbell)",
        BicepCurlDumbbell => "bicep-curl-dumbbell", Dumbbell, Curl, "Bicep Curl (Dumbbell)",
        BirdDog => "bird-dog", Bodyweight, BirdDog, "Bird Dog",
        BoxJump => "box-jump", Bodyweight, BoxJump, "Box Jump",
        BridgeWithLegExtension => "bridge-with-leg-extension", Bodyweight, BridgeWithLegExtension, "Bridge with Leg Extension",
        BroadJump => "broad-jump", Bodyweight, BroadJump, "Broad Jump",
        BulgarianSplitSquatBarbell => "bulgarian-split-squat-barbell", Barbell, Squat, "Bulgarian Split Squat (Barbell)",
        BulgarianSplitSquatDumbbell => "bulgarian-split-squat-dumbbell", Dumbbell, Squat, "Bulgarian Split Squat (Dumbbell)",
        Burpee => "burpee", Bodyweight, Burpee, "Burpee",
        BurpeeOverTheBar => "burpee-over-the-bar", Bodyweight, Burpee, "Burpee Over the Bar",
        ButterflyPecDeck => "butterfly-pec-deck", Machine, PecFly, "Butterfly (Pec Deck)",
        CableCrossover => "cable-crossover", Cable, PecFly, "Cable Crossover",
        CableTwistUpToDown => "cable-twist-up-to-down", Cable, TrunkRotation, "Cable Twist (Up to Down)",
        ChestDip => "chest-dip", Bodyweight, Dip, "Chest Dip",
        ChestPressMachine => "chest-press-machine", Machine, BenchPress, "Chest Press (Machine)",
        ChestSupportedInclineRowDumbbell => "chest-supported-incline-row-dumbbell", Dumbbell, Row, "Chest Supported Incline Row (Dumbbell)",
        ChestSupportedYRaiseDumbbell => "chest-supported-y-raise-dumbbell", Dumbbell, RearDeltRaise, "Chest Supported Y Raise (Dumbbell)",
        ChinUp => "chin-up", Bodyweight, PullUp, "Chin-Up",
        ClapPushUp => "clap-push-up", Bodyweight, PushUp, "Clap Push-Up",
        CleanAndPress => "clean-and-press", Barbell, CleanAndPress, "Clean and Press (Barbell)",
        CloseGripBenchPressBarbell => "close-grip-bench-press-barbell", Barbell, BenchPress, "Close Grip Bench Press (Barbell)",
        CloseGripPushUp => "close-grip-push-up", Bodyweight, PushUp, "Close Grip Push-Up",
        Crunch => "crunch", Bodyweight, Crunch, "Crunch",
        CrushGripCurlKettlebell => "crush-grip-curl-kettlebell", Kettlebell, Curl, "Crush Grip Curl (Kettlebell)",
        CyclistSquat => "cyclist-squat", Bodyweight, Squat, "Cyclist Squat",
        DeadBug => "dead-bug", Bodyweight, DeadBug, "Dead Bug",
        DeadliftBarbell => "deadlift-barbell", Barbell, Deadlift, "Deadlift (Barbell)",
        DeadliftDumbbell => "deadlift-dumbbell", Dumbbell, Deadlift, "Deadlift (Dumbbell)",
        DeclineCrunch => "decline-crunch", Bodyweight, Crunch, "Decline Crunch",
        DeficitPushups => "deficit-pushups", Bodyweight, PushUp, "Deficit Push-Up",
        DevilPressDumbbell => "devil-press-dumbbell", Dumbbell, DevilPress, "Devil Press (Dumbbell)",
        DownwardDogToPlancheLean => "downward-dog-to-planche-lean", Bodyweight, SerratusActivation, "Downward Dog to Planche Lean",
        DropSnatch => "drop-snatch", Barbell, Snatch, "Drop Snatch (Barbell)",
        DumbbellSnatch => "dumbbell-snatch", Dumbbell, Snatch, "Dumbbell Snatch",
        FacePullCable => "face-pull-cable", Cable, FacePull, "Face Pull (Cable)",
        FloorPressDumbbell => "floor-press-dumbbell", Dumbbell, BenchPress, "Floor Press (Dumbbell)",
        FrontLeverRaise => "front-lever-raise", Bodyweight, FrontLeverRaise, "Front Lever Raise",
        FrontRaiseBand => "front-raise-band", Band, FrontRaise, "Front Raise (Band)",
        FrontSquatBarbell => "front-squat-barbell", Barbell, Squat, "Front Squat (Barbell)",
        FrontSquatDumbbell => "front-squat-dumbbell", Dumbbell, Squat, "Front Squat (Dumbbell)",
        GobletSquat => "goblet-squat", Dumbbell, Squat, "Goblet Squat (Dumbbell)",
        GoodMorningBarbell => "good-morning-barbell", Barbell, GoodMorning, "Good Morning (Barbell)",
        HammerCurlCable => "hammer-curl-cable", Cable, Curl, "Hammer Curl (Cable)",
        HammerCurlDumbbell => "hammer-curl-dumbbell", Dumbbell, Curl, "Hammer Curl (Dumbbell)",
        HammerTwists => "hammer-twists", Bodyweight, ForearmRotation, "Hammer Twist",
        HandstandPushUp => "handstand-push-up", Bodyweight, HandstandPushUp, "Handstand Push-Up",
        HandstandShoulderTap => "handstand-shoulder-tap", Bodyweight, HandstandShoulderTap, "Handstand Shoulder Tap",
        HangHighPull => "hang-high-pull", Barbell, HighPull, "Hang High Pull (Barbell)",
        HangSnatch => "hang-snatch", Barbell, Snatch, "Hang Snatch (Barbell)",
        HangSnatchDumbbell => "hang-snatch-dumbbell", Dumbbell, Snatch, "Hang Snatch (Dumbbell)",
        HangingKneeRaise => "hanging-knee-raise", Bodyweight, LegRaise, "Hanging Knee Raise",
        HangingLegRaise => "hanging-leg-raise", Bodyweight, LegRaise, "Hanging Leg Raise",
        HangingLSitComplex => "hanging-l-sit-complex", Bodyweight, LSit, "Hanging L-Sit Complex",
        HipSnatch => "hip-snatch", Barbell, Snatch, "Hip Snatch (Barbell)",
        HipThrustBarbell => "hip-thrust-barbell", Barbell, HipThrust, "Hip Thrust (Barbell)",
        InclineBenchPressBarbell => "incline-bench-press-barbell", Barbell, BenchPress, "Incline Bench Press (Barbell)",
        InclineBenchPressDumbbell => "incline-bench-press-dumbbell", Dumbbell, BenchPress, "Incline Bench Press (Dumbbell)",
        InvertedRow => "inverted-row", Bodyweight, Row, "Inverted Row",
        JumpLunge => "jump-lunge", Bodyweight, JumpLunge, "Jump Lunge",
        KettlebellClean => "kettlebell-clean", Kettlebell, Clean, "Kettlebell Clean",
        KettlebellCleanAndPress => "kettlebell-clean-and-press", Kettlebell, CleanAndPress, "Kettlebell Clean and Press",
        KettlebellSwing => "kettlebell-swing", Kettlebell, KettlebellSwing, "Kettlebell Swing",
        LandmineRotation => "landmine-rotation", Barbell, TrunkRotation, "Landmine Rotation",
        LatPulldownCable => "lat-pulldown-cable", Cable, LatPulldown, "Lat Pulldown (Cable)",
        LatPulldownCloseGripCable => "lat-pulldown-close-grip-cable", Cable, LatPulldown, "Close Grip Lat Pulldown (Cable)",
        LateralRaiseBand => "lateral-raise-band", Band, LateralRaise, "Lateral Raise (Band)",
        LateralRaiseCable => "lateral-raise-cable", Cable, LateralRaise, "Lateral Raise (Cable)",
        LateralRaiseDumbbell => "lateral-raise-dumbbell", Dumbbell, LateralRaise, "Lateral Raise (Dumbbell)",
        LeanAwayLateralRaiseCable => "lean-away-lateral-raise-cable", Cable, LateralRaise, "Lean-Away Lateral Raise (Cable)",
        LegExtensionMachine => "leg-extension-machine", Machine, LegExtension, "Leg Extension (Machine)",
        LegPressMachine => "leg-press-machine", Machine, LegPress, "Leg Press (Machine)",
        LowRowSuspension => "low-row-suspension", Bodyweight, Row, "Low Row (Suspension)",
        LungeDumbbell => "lunge-dumbbell", Dumbbell, Lunge, "Lunge (Dumbbell)",
        LyingLegCurlMachine => "lying-leg-curl-machine", Machine, LegCurl, "Lying Leg Curl (Machine)",
        LyingOverheadTricepsExtensionBarbell => "lying-overhead-triceps-extension-barbell", Barbell, TricepsExtension, "Lying Overhead Triceps Extension (Barbell)",
        MuscleSnatchIntoOverheadSquat => "muscle-snatch-into-overhead-squat", Barbell, SnatchComplex, "Muscle Snatch into Overhead Squat (Barbell)",
        NeutralGripPullUp => "neutral-grip-pull-up", Bodyweight, PullUp, "Neutral Grip Pull-Up",
        NordicHamstringsCurls => "nordic-hamstrings-curls", Bodyweight, LegCurl, "Nordic Hamstring Curl",
        OverheadLateralRaise => "overhead-lateral-raise", Plate, LateralRaise, "Overhead Lateral Raise (Plate)",
        OverheadPressBarbell => "overhead-press-barbell", Barbell, OverheadPress, "Overhead Press (Barbell)",
        OverheadPressDumbbell => "overhead-press-dumbbell", Dumbbell, OverheadPress, "Overhead Press (Dumbbell)",
        OverheadSquat => "overhead-squat", Barbell, Squat, "Overhead Squat (Barbell)",
        OverheadTricepsExtensionBarbell => "overhead-triceps-extension-barbell", Barbell, TricepsExtension, "Overhead Triceps Extension (Barbell)",
        OverheadTricepsExtensionCable => "overhead-triceps-extension-cable", Cable, TricepsExtension, "Overhead Triceps Extension (Cable)",
        PauseSquatBarbell => "pause-squat-barbell", Barbell, Squat, "Pause Squat (Barbell)",
        PendlayRowBarbell => "pendlay-row-barbell", Barbell, Row, "Pendlay Row (Barbell)",
        PikeCompression => "pike-compression", Bodyweight, PikeCompression, "Pike Compression",
        PikePullThrough => "pike-pull-through", Bodyweight, PikeCompression, "Pike Pull-Through",
        PlankPushup => "plank-pushup", Bodyweight, PushUp, "Plank Push-Up",
        PlankWithObliqueCrunch => "plank-with-oblique-crunch", Bodyweight, PlankWithObliqueCrunch, "Plank with Oblique Crunch",
        Pogo => "pogo", Bodyweight, Pogo, "Pogo",
        PowerClean => "power-clean", Barbell, Clean, "Power Clean (Barbell)",
        PowerMuscleSnatch => "power-muscle-snatch", Barbell, Snatch, "Power Muscle Snatch (Barbell)",
        PreacherCurlBarbell => "preacher-curl-barbell", Barbell, Curl, "Preacher Curl (Barbell)",
        PreacherCurlDumbbell => "preacher-curl-dumbbell", Dumbbell, Curl, "Preacher Curl (Dumbbell)",
        PullUp => "pull-up", Bodyweight, PullUp, "Pull-Up",
        PullUpNegative => "pull-up-negative", Bodyweight, PullUp, "Pull-Up Negative",
        PulloverBarbell => "pullover-barbell", Barbell, StraightArmPulldown, "Pullover (Barbell)",
        PushPress => "push-press", Barbell, PushPress, "Push Press (Barbell)",
        PushPressDumbbell => "push-press-dumbbell", Dumbbell, PushPress, "Push Press (Dumbbell)",
        PushUp => "push-up", Bodyweight, PushUp, "Push-Up",
        RearDeltRaiseDumbbell => "rear-delt-raise-dumbbell", Dumbbell, RearDeltRaise, "Rear Delt Raise (Dumbbell)",
        RenegadeRowDumbbell => "renegade-row-dumbbell", Dumbbell, RenegadeRow, "Renegade Row (Dumbbell)",
        ReverseLungeBarbell => "reverse-lunge-barbell", Barbell, Lunge, "Reverse Lunge (Barbell)",
        RingDip => "ring-dip", Bodyweight, Dip, "Ring Dip",
        RingPushups => "ring-pushups", Bodyweight, PushUp, "Ring Push-Up",
        RingRows => "ring-rows", Bodyweight, Row, "Ring Row",
        RomanianDeadliftBarbell => "romanian-deadlift-barbell", Barbell, RomanianDeadlift, "Romanian Deadlift (Barbell)",
        RowKettlebell => "row-kettlebell", Kettlebell, Row, "Row (Kettlebell)",
        SandbagGoodMorning => "sandbag-good-morning", Sandbag, GoodMorning, "Sandbag Good Morning",
        SandbagSquat => "sandbag-squat", Sandbag, Squat, "Sandbag Squat",
        SandbagToShoulder => "sandbag-to-shoulder", Sandbag, SandbagToShoulder, "Sandbag to Shoulder",
        ScapularPullUps => "scapular-pull-ups", Bodyweight, ScapularControl, "Scapular Pull-Up",
        SeatedCableRowVGripCable => "seated-cable-row-v-grip-cable", Cable, Row, "Seated Cable Row, V-Grip (Cable)",
        SeatedCalfRaiseMachine => "seated-calf-raise-machine", Machine, CalfRaise, "Seated Calf Raise (Machine)",
        SeatedInclineCurlDumbbell => "seated-incline-curl-dumbbell", Dumbbell, Curl, "Seated Incline Curl (Dumbbell)",
        SeatedLegCurlMachine => "seated-leg-curl-machine", Machine, LegCurl, "Seated Leg Curl (Machine)",
        SeatedWristExtensionBarbell => "seated-wrist-extension-barbell", Barbell, WristExtension, "Seated Wrist Extension (Barbell)",
        SerratusRock => "serratus-rock", Bodyweight, SerratusActivation, "Serratus Rock",
        ShoulderInternalExternalRotation => "shoulder-internal-external-rotation", Band, ShoulderRotation, "Shoulder Internal and External Rotation (Band)",
        ShrugDumbbell => "shrug-dumbbell", Dumbbell, Shrug, "Shrug (Dumbbell)",
        SingleArmCableRow => "single-arm-cable-row", Cable, Row, "Single Arm Cable Row",
        SingleArmCleanAndJerkKettlebell => "single-arm-clean-and-jerk-kettlebell", Kettlebell, CleanAndJerk, "Single Arm Clean and Jerk (Kettlebell)",
        SingleArmDevilPressDumbbell => "single-arm-devil-press-dumbbell", Dumbbell, DevilPress, "Single Arm Devil Press (Dumbbell)",
        SingleArmOverheadTricepsExtensionCable => "single-arm-overhead-triceps-extension-cable", Cable, TricepsExtension, "Single Arm Overhead Triceps Extension (Cable)",
        SingleArmOverheadTricepsExtensionDumbbell => "single-arm-overhead-triceps-extension-dumbbell", Dumbbell, TricepsExtension, "Single Arm Overhead Triceps Extension (Dumbbell)",
        SingleArmRowDumbbell => "single-arm-row-dumbbell", Dumbbell, Row, "Single Arm Row (Dumbbell)",
        SingleLegDeadliftBarbell => "single-leg-deadlift-barbell", Barbell, Deadlift, "Single Leg Deadlift (Barbell)",
        SingleLegExtensions => "single-leg-extensions", Machine, LegExtension, "Single Leg Extension (Machine)",
        SingleLegRomanianDeadliftBarbell => "single-leg-romanian-deadlift-barbell", Barbell, RomanianDeadlift, "Single Leg Romanian Deadlift (Barbell)",
        SingleLegRomanianDeadliftDumbbell => "single-leg-romanian-deadlift-dumbbell", Dumbbell, RomanianDeadlift, "Single Leg Romanian Deadlift (Dumbbell)",
        SissySquat => "sissy-squat", Bodyweight, Squat, "Sissy Squat",
        SitUp => "sit-up", Bodyweight, SitUp, "Sit-Up",
        SkullcrusherBarbell => "skullcrusher-barbell", Barbell, TricepsExtension, "Skullcrusher (Barbell)",
        SkullcrusherKettlebell => "skullcrusher-kettlebell", Kettlebell, TricepsExtension, "Skullcrusher (Kettlebell)",
        SleeperStretch => "sleeper-stretch", Bodyweight, ShoulderStretch, "Sleeper Stretch",
        Snatch => "snatch", Barbell, Snatch, "Snatch (Barbell)",
        SnatchBalance => "snatch-balance", Barbell, Snatch, "Snatch Balance (Barbell)",
        SnatchGripBehindTheNeckPress => "snatch-grip-behind-the-neck-press", Barbell, OverheadPress, "Snatch Grip Behind the Neck Press (Barbell)",
        SplitSquatDumbbell => "split-squat-dumbbell", Dumbbell, Squat, "Split Squat (Dumbbell)",
        StandingCalfRaiseDumbbell => "standing-calf-raise-dumbbell", Dumbbell, CalfRaise, "Standing Calf Raise (Dumbbell)",
        StepUpDumbbell => "step-up-dumbbell", Dumbbell, StepUp, "Step-Up (Dumbbell)",
        StraightArmLatPulldownCable => "straight-arm-lat-pulldown-cable", Cable, StraightArmPulldown, "Straight Arm Lat Pulldown (Cable)",
        StraightLegDeadliftBarbell => "straight-leg-deadlift-barbell", Barbell, Deadlift, "Straight Leg Deadlift (Barbell)",
        ThrusterBarbell => "thruster-barbell", Barbell, Thruster, "Thruster (Barbell)",
        ThrusterDumbbell => "thruster-dumbbell", Dumbbell, Thruster, "Thruster (Dumbbell)",
        ThrusterKettlebell => "thruster-kettlebell", Kettlebell, Thruster, "Thruster (Kettlebell)",
        ToeTouch => "toe-touch", Bodyweight, HamstringStretch, "Toe Touch",
        ToesToBar => "toes-to-bar", Bodyweight, ToesToBar, "Toes to Bar",
        TricepsDip => "triceps-dip", Bodyweight, Dip, "Triceps Dip",
        TricepsPushdownCable => "triceps-pushdown-cable", Cable, TricepsPushdown, "Triceps Pushdown (Cable)",
        VUp => "v-up", Bodyweight, SitUp, "V-Up",
        WallBall => "wall-ball", MedicineBall, WallBall, "Wall Ball",
        WallClimbs => "wall-climbs", Bodyweight, WallClimb, "Wall Climb",
        WeightedJumpSquat => "weighted-jump-squat", Dumbbell, JumpSquat, "Weighted Jump Squat (Dumbbell)",
        WristExtensionDumbbell => "wrist-extension-dumbbell", Dumbbell, WristExtension, "Wrist Extension (Dumbbell)",
        WristFlexionDumbbell => "wrist-flexion-dumbbell", Dumbbell, WristFlexion, "Wrist Flexion (Dumbbell)",
    }
}

vocabulary! {
    /// Exercises counted in elapsed time.
    ///
    /// `SledPush` is here because our category beats the source's: Hevy calls it
    /// distance-and-duration, and what it holds is thirty seconds and a zero
    /// distance on every one of its nine sets.
    DurationExercise {
        AirBike => "air-bike", Machine, AirBike, "Air Bike",
        CouchStretch => "couch-stretch", Bodyweight, HipFlexorStretch, "Couch Stretch",
        DeadHang => "dead-hang", Bodyweight, DeadHang, "Dead Hang",
        HandstandHold => "handstand-hold", Bodyweight, HandstandHold, "Handstand Hold",
        JumpRope => "jump-rope", Bodyweight, JumpRope, "Jump Rope",
        NinetyNinety => "ninety-ninety", Bodyweight, HipExternalRotatorStretch, "90/90",
        PigeonStretch => "pigeon-stretch", Bodyweight, HipExternalRotatorStretch, "Pigeon Stretch",
        SkiErg => "ski-erg", Machine, SkiErg, "Ski Erg",
        SledPush => "sled-push", Sled, SledPush, "Sled Push",
        SquattingGroinStretch => "squatting-groin-stretch", Bodyweight, GroinStretch, "Squatting Groin Stretch",
        StandingStraddleFold => "standing-straddle-fold", Bodyweight, GroinStretch, "Standing Straddle Fold",
        Stretching => "stretching", Bodyweight, Stretching, "Stretching",
        WarmUp => "warm-up", Bodyweight, WarmUp, "Warm-Up",
        SuitcaseHold => "suitcase-hold", Dumbbell, Carry, "Suitcase Hold (Dumbbell)",
    }
}

/// Whether a held position works both sides at once or one side at a time.
///
/// **Not the laterality this module refuses.** That refusal is about identity —
/// a suitcase carry is the single-arm farmer's carry, and naming absorbs it, so
/// there is no `laterality` axis making `pull-up × single-arm` constructible.
/// This is a total function *over* identity, the same standing `Implement` has:
/// nothing exists that was not declared, and no exercise gains a variant.
///
/// What makes it matter is that a hold worked one side at a time is only half
/// prescribed when it is issued once. A couch stretch is sixty seconds per leg,
/// so a session naming it once names two minutes of work — and the record has
/// said so all along: every couch stretch and every 90/90 in the corpus is two
/// sets, and every dead hang is one.
///
/// It is declared for held exercises only, and deliberately. A movement counted
/// in repetitions carries its sides inside the set — the corpus prescribes a
/// Bulgarian split squat and a single-leg Romanian deadlift in threes, exactly
/// as it does a back squat — so reading a per-side count onto them would double
/// work nobody asked to double.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sides {
    /// Both at once. One hold is the whole of it.
    Together,
    /// One at a time, so the position is held once per side.
    Separately,
}

impl Sides {
    /// How many times the position is held to work it through.
    ///
    /// Two is anatomy rather than a parameter: a body has two sides, and the
    /// authored duration in `Programme::static_hold` is what each of
    /// them is held for.
    pub const fn holds(self) -> u32 {
        match self {
            Self::Together => 1,
            Self::Separately => 2,
        }
    }
}

impl DurationExercise {
    /// Whether this position is held on both sides at once or on each in turn.
    ///
    /// Exhaustive and hand-written rather than a column on the vocabulary
    /// macro: thirteen members can be read in one screen, adding a fourteenth is
    /// a compile error until someone says which it is, and the question is
    /// meaningless for the exercises counted in reps.
    pub const fn sides(self) -> Sides {
        match self {
            // A hip flexor and a hip external rotator belong to one leg, and
            // the operator has never recorded either any other way. The pigeon
            // is a second external rotator stretch and is held the same way.
            // A suitcase hold has one hand on the weight, so each side is held
            // in turn too.
            Self::CouchStretch | Self::NinetyNinety | Self::PigeonStretch | Self::SuitcaseHold => {
                Sides::Separately
            }
            // Both legs, both arms, or no side to speak of. A squatting groin
            // stretch and a standing straddle fold open both hips at once.
            Self::AirBike
            | Self::SkiErg
            | Self::DeadHang
            | Self::HandstandHold
            | Self::JumpRope
            | Self::SledPush
            | Self::SquattingGroinStretch
            | Self::StandingStraddleFold
            | Self::Stretching
            // An unspecified amount of warming up, which is what the operator
            // says Garmin's `WARM_UP` is: a collection of warm-up exercises
            // nothing will recover. Not a position held per side.
            | Self::WarmUp => Sides::Together,
        }
    }
}

vocabulary! {
    /// Exercises counted in ground covered.
    ///
    /// A carry and a run are both this. `Running` was briefly its own measure,
    /// carrying the duration alongside — until the records showed every entry
    /// repeating one identical distance and time across all its sets, which is an
    /// interval target rather than anything that was measured.
    DistanceExercise {
        FarmersWalk => "farmers-walk", Dumbbell, Carry, "Farmer's Walk (Dumbbell)",
        Running => "running", Bodyweight, Running, "Running",
        SuitcaseCarry => "suitcase-carry", Dumbbell, Carry, "Suitcase Carry (Dumbbell)",
        WalkingLungeDumbbell => "walking-lunge-dumbbell", Dumbbell, Lunge, "Walking Lunge (Dumbbell)",
    }
}

/// One of ours, whichever vocabulary it came from.
///
/// The measure is not a field: it is which variant this is. That is what makes
/// a stored measurement type unnecessary and a disagreement between a set and
/// its exercise unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Exercise {
    Reps(RepsExercise),
    Duration(DurationExercise),
    Distance(DistanceExercise),
}

impl Exercise {
    /// The exercise a vocabulary key names, whichever of the three it is in.
    ///
    /// **The one place the three vocabularies are tried in turn.** A key belongs
    /// to exactly one of them, so the order is not a precedence — but having two
    /// callers each write their own sequence is how a key that stops parsing in
    /// one of them starts silently reading as `None` in the other.
    ///
    /// It was in `cli::wizard` until 2026-08-30, which put the vocabulary
    /// lookup in a transport.
    #[must_use]
    pub fn named(key: &str) -> Option<Self> {
        if let Ok(reps) = RepsExercise::try_from(key.to_owned()) {
            return Some(Self::Reps(reps));
        }
        if let Ok(duration) = DurationExercise::try_from(key.to_owned()) {
            return Some(Self::Duration(duration));
        }
        DistanceExercise::try_from(key.to_owned())
            .ok()
            .map(Self::Distance)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reps(exercise) => exercise.as_str(),
            Self::Duration(exercise) => exercise.as_str(),
            Self::Distance(exercise) => exercise.as_str(),
        }
    }

    /// The name a person would write, whichever vocabulary it came from.
    ///
    /// Beside `as_str` rather than instead of it, and not `Display`: `Display`
    /// is the key because `FromStr` reads the key, and the two agree.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Reps(exercise) => exercise.name(),
            Self::Duration(exercise) => exercise.name(),
            Self::Distance(exercise) => exercise.name(),
        }
    }

    /// What this exercise is loaded with, whichever vocabulary it came from.
    pub const fn implement(self) -> Implement {
        match self {
            Self::Reps(exercise) => exercise.implement(),
            Self::Duration(exercise) => exercise.implement(),
            Self::Distance(exercise) => exercise.implement(),
        }
    }

    /// Which movement this exercise is one of, whichever vocabulary it came
    /// from.
    pub const fn movement(self) -> Movement {
        match self {
            Self::Reps(exercise) => exercise.movement(),
            Self::Duration(exercise) => exercise.movement(),
            Self::Distance(exercise) => exercise.movement(),
        }
    }

    /// The name of the measure this exercise is counted in. For the store and
    /// for a message; the type is the authority.
    pub const fn measure(self) -> &'static str {
        match self {
            Self::Reps(_) => "reps",
            Self::Duration(_) => "duration",
            Self::Distance(_) => "distance",
        }
    }
}

impl fmt::Display for Exercise {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A movement, described as far as a source stated it.
///
/// **What a source reaches when it names a movement and no exercise.** Garmin's
/// `ROW` is a row; which row it was is not in the record, and the vocabulary has
/// no `row` to place it on because every member of that family names an
/// implement or a posture. Before this existed the adapter refused all 285 such
/// sets and their loads, reps and clock went with them.
///
/// **It describes without defining.** A description is never an exercise and
/// never becomes one: `row (barbell)` does not name `bent-over-row-barbell`,
/// because "bent over" is a posture the watch did not state and this layer does
/// not get to supply. What it supports is matching — a source that does know
/// the exercise can be reconciled against it at the canonical layer (#247) —
/// and reading, so a set is no longer blank.
///
/// **A facet is stated or absent, never guessed.** The operator, 2026-09-29,
/// set the order the two mechanisms compose in: recorded values first, because
/// *"a row at 15.875 kg is not a barbell row whatever the default says"*, then
/// convention where the movement has one, and unstated otherwise. Frequency is
/// not a third mechanism and he rejected it by name — `preacher-curl-barbell`
/// is his most-performed curl and *"a curl"* still does not mean a preacher
/// curl.
///
/// **The implement is the only facet so far**, because it is the only one the
/// watch's bare categories turn on. Posture and laterality are facets the same
/// shape takes when a source states them (#294); adding one is a field, not a
/// new kind of thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Description {
    movement: Movement,
    implement: Option<Implement>,
}

impl Description {
    /// A movement and nothing else, which is what a bare category states.
    #[must_use]
    pub const fn of(movement: Movement) -> Self {
        Self {
            movement,
            implement: None,
        }
    }

    /// The same movement, with the implement the record separates.
    #[must_use]
    pub const fn loaded_with(self, implement: Implement) -> Self {
        Self {
            implement: Some(implement),
            ..self
        }
    }

    pub const fn movement(self) -> Movement {
        self.movement
    }

    /// What it was loaded with, where the record says. `None` is the source
    /// stating nothing, not bodyweight — a bodyweight movement says so.
    pub const fn implement(self) -> Option<Implement> {
        self.implement
    }
}

impl fmt::Display for Description {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.implement {
            Some(implement) => write!(f, "{} ({implement})", self.movement),
            None => write!(f, "{}", self.movement),
        }
    }
}

/// Why a source's exercise could not be named.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a source's exercise needs an identifier and a name, and this one had {what} blank")]
pub struct BlankSourceExercise {
    what: &'static str,
}

/// What a source calls one of its exercises, as stable as the source keeps it.
///
/// **Opaque, and only ever compared.** It is whatever the source keys its
/// exercises on — Hevy's template id — and nothing reads meaning into it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceExerciseId(String);

impl TryFrom<String> for SourceExerciseId {
    type Error = BlankSourceExercise;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = value.trim();
        if value.is_empty() {
            return Err(BlankSourceExercise {
                what: "the identifier",
            });
        }
        Ok(Self(value.to_owned()))
    }
}

crate::newtype::string_name!(SourceExerciseId, BlankSourceExercise);

/// The name a source gives one of its exercises.
///
/// **A name, never an identity.** Sources rename exercises in place, so two
/// names can be one exercise; [`SourceExerciseId`] is what says which.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceExerciseName(String);

impl TryFrom<String> for SourceExerciseName {
    type Error = BlankSourceExercise;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = value.trim();
        if value.is_empty() {
            return Err(BlankSourceExercise { what: "the name" });
        }
        Ok(Self(value.to_owned()))
    }
}

crate::newtype::string_name!(SourceExerciseName, BlankSourceExercise);

/// An exercise in a source's terms, which none of ours is mapped to yet.
///
/// **§ 8's passthrough.** Mapping defaults to passthrough, so an exercise the
/// vocabulary does not cover enters the record as the source named it rather
/// than stopping the run. The operator, 2026-12-08, on Hevy's: *"Use Hevy's
/// name"* (#1008). Once he rules what it is, a mapping ships and the record is
/// derived again in our terms.
///
/// **Identity is the source's identifier, and the name is only read.** It is
/// never prescribed and never the same exercise as another source's.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceExercise {
    pub id: SourceExerciseId,
    pub name: SourceExerciseName,
}

impl fmt::Display for SourceExercise {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name.as_str())
    }
}

/// An exercise named in our vocabulary, or passed through in a source's terms.
///
/// `E` is the vocabulary of the measure, so a passed-through exercise is
/// counted in reps, a duration or a distance exactly as one of ours is, and a
/// set still cannot disagree with its exercise.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Named<E> {
    /// One of ours.
    Ours(E),
    /// The source's, under its own name (§ 8).
    Source(SourceExercise),
}

impl<E: Copy> Named<E> {
    /// Ours, where it is ours. `None` for a source's exercise, which nothing
    /// that works in our vocabulary — a prescription, a lift's history — reads.
    pub const fn ours(&self) -> Option<E> {
        match self {
            Self::Ours(exercise) => Some(*exercise),
            Self::Source(_) => None,
        }
    }

    /// The source's exercise, where it is one.
    pub const fn source(&self) -> Option<&SourceExercise> {
        match self {
            Self::Ours(_) => None,
            Self::Source(exercise) => Some(exercise),
        }
    }
}

impl<E: fmt::Display> fmt::Display for Named<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ours(exercise) => write!(f, "{exercise}"),
            Self::Source(exercise) => write!(f, "{exercise}"),
        }
    }
}

impl<E> From<E> for Named<E> {
    fn from(exercise: E) -> Self {
        Self::Ours(exercise)
    }
}

macro_rules! named_name {
    ($($vocabulary:ty),+) => {
        $(
            impl Named<$vocabulary> {
                /// The name a person would read: ours, or the source's own.
                pub fn name(&self) -> &str {
                    match self {
                        Self::Ours(exercise) => exercise.name(),
                        Self::Source(exercise) => exercise.name.as_str(),
                    }
                }
            }
        )+
    };
}

named_name!(RepsExercise, DurationExercise, DistanceExercise);
