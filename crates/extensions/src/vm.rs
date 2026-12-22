use crate::{
    compiler::{Function, Op, Program},
    score::{Score, index, lane},
};
use anyhow::{Context, Result, ensure};
use cadence_core::MAX_NOTES;

const FUEL: usize = 5_000_000;

fn function(fun: Function, args: &[f64], score: &Score<'_>, rng: &mut u32) -> Result<f64> {
    use Function::*;
    let value = match fun {
        Random => {
            *rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            *rng as f64 / 4294967296.
        }
        Time => score.note(args[0])?.start,
        Beats => score.note(args[0])?.length,
        Pitch => score.note(args[0])?.pitch as f64,
        Velocity => score.note(args[0])?.velocity as f64,
        Base => score.track.base(lane(args[0])?) as f64,
        Read => {
            ensure!(
                (0.0..=score.clip.length).contains(&args[1]),
                "read time must fit the clip"
            );
            score
                .track
                .value_at(lane(args[0])?, score.clip.start + args[1]) as f64
        }
        Abs => args[0].abs(),
        Min => args[0].min(args[1]),
        Max => args[0].max(args[1]),
        Clamp => {
            ensure!(args[1] <= args[2], "clamp lower bound exceeds upper bound");
            args[0].clamp(args[1], args[2])
        }
        Round => args[0].round(),
        Floor => args[0].floor(),
        Ceil => args[0].ceil(),
        Sin => args[0].sin(),
        Cos => args[0].cos(),
        Sqrt => args[0].sqrt(),
        Pow => args[0].powf(args[1]),
        Pick => args[1 + index(args[0], args.len() - 1).context("pick")?],
        Lerp => args[0] + (args[1] - args[0]) * args[2],
    };
    Ok(value)
}

fn boolean(test: bool) -> f64 {
    if test { 1. } else { 0. }
}

pub(super) fn run(
    program: &Program,
    score: &mut Score<'_>,
    params: &[f64],
    seed: u32,
) -> Result<()> {
    let mut vars = vec![
        score.clip.length,
        score.notes.len() as f64,
        score.selected as f64,
        score.clip.start,
        score.tempo(),
        boolean(score.clip.audio.is_some()),
        seed as f64,
    ];
    debug_assert_eq!(vars.len(), crate::compiler::INPUTS.len());
    vars.extend_from_slice(params);
    vars.resize(program.slots, 0.);
    let mut rng = seed;
    let mut stack = Vec::<f64>::new();
    let mut ip = 0;
    let mut line = 0;
    let mut fuel = FUEL;
    let result = (|| -> Result<()> {
        use Op::*;
        while let Some(&(op, here)) = program.code.get(ip) {
            line = here;
            ensure!(
                fuel > 0,
                "Execution budget of {FUEL} instructions exhausted. Reduce nested loops or use a smaller selection."
            );
            fuel -= 1;
            ip += 1;
            match op {
                Push(v) => stack.push(v),
                Load(slot) => stack.push(vars[slot]),
                Store(slot) => vars[slot] = stack.pop().unwrap(),
                IfFalse(to) => {
                    if stack.pop().unwrap() == 0. {
                        ip = to
                    }
                }
                Jump(to) => ip = to,
                Short(on, to) => {
                    if (stack.pop().unwrap() != 0.) == on {
                        stack.push(boolean(on));
                        ip = to;
                    }
                }
                Loop(slot, to) => {
                    let n = *stack.last().unwrap();
                    ensure!(
                        n.fract() == 0. && (0.0..=MAX_NOTES as f64).contains(&n),
                        "Loop bound must be a whole number 0..{MAX_NOTES}, got {n}"
                    );
                    if n == 0. {
                        stack.pop();
                        ip = to;
                    }
                    vars[slot] = 0.;
                }
                Next(slot, to) => {
                    vars[slot] += 1.;
                    if vars[slot] < *stack.last().unwrap() {
                        ip = to;
                    } else {
                        stack.pop();
                    }
                }
                Emit | Set => {
                    let v = stack.pop().unwrap();
                    let p = stack.pop().unwrap();
                    let d = stack.pop().unwrap();
                    let t = stack.pop().unwrap();
                    let i = matches!(op, Set).then(|| stack.pop().unwrap());
                    score.put(i, t, d, p, v)?;
                }
                Drop => score.remove(stack.pop().unwrap())?,
                Mix => {
                    let v = stack.pop().unwrap();
                    score.mix(lane(stack.pop().unwrap())?, v)?;
                }
                Point => {
                    let v = stack.pop().unwrap();
                    let t = stack.pop().unwrap();
                    score.point(lane(stack.pop().unwrap())?, t, v)?;
                }
                Neg => *stack.last_mut().unwrap() *= -1.,
                Not => *stack.last_mut().unwrap() = boolean(*stack.last().unwrap() == 0.),
                Call(fun, n) => {
                    let first = stack.len() - n;
                    let value = function(fun, &stack[first..], score, &mut rng)?;
                    stack.truncate(first);
                    stack.push(value);
                }
                _ => {
                    let b = stack.pop().unwrap();
                    let a = stack.pop().unwrap();
                    stack.push(match op {
                        Add => a + b,
                        Sub => a - b,
                        Mul => a * b,
                        Div => {
                            ensure!(b != 0., "Division by zero");
                            a / b
                        }
                        Rem => {
                            ensure!(b != 0., "Remainder by zero");
                            a.rem_euclid(b)
                        }
                        Eq => boolean(a == b),
                        Ne => boolean(a != b),
                        Lt => boolean(a < b),
                        Gt => boolean(a > b),
                        Le => boolean(a <= b),
                        Ge => boolean(a >= b),
                        _ => unreachable!(),
                    });
                }
            }
            ensure!(
                stack.last().is_none_or(|n| n.is_finite()),
                "Math result is not finite"
            );
        }
        debug_assert!(stack.is_empty());
        Ok(())
    })();
    result.with_context(|| format!("Line {line}"))
}
