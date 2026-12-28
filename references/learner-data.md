# Learner-outcome data protocol (round 125 closure)

Everything closable without real learners is closed: instrument,
anonymous intake, statistics, and this protocol. The only remaining
gate is real paired data from a real cohort — fabricating it would
be an honesty regression, so `learner_outcome_measured` stays
`false` until data below is supplied.

## Collect (per learner, anonymous)

1. Pre-test: the lesson's conceptual why-items (not recall items),
   scored 0..max_score, BEFORE the lesson.
2. Lesson run (any device; note device class only, no identity).
3. Parallel post-test: same constructs, different surface items.
4. Optional delayed retention re-test (same parallel form).

No names, emails, device ids, or timestamps finer than the day.
One row per learner: `pre,post` only.

## Template

```csv
pre,post
40,70
50,80
```

Header must be exactly `pre,post`; identifier columns are rejected
fail-closed; cap 10,000 rows; scores outside 0..max_score rejected.

## Analyse

MCP `learner-outcome-audit` with `cohort_csv` (or `pre_post` pairs)
computes Hake class gain, mean individual gain, Bao normalized
change (losses handled), paired Cohen dz, ceiling count, and
methodological caveats in-band. Report gains next to the raw means,
never alone; no control group = no causal claim; pre-test
sensitization and regression to the mean are named in the output.

## Close the gate

Supply one real cohort CSV for one lesson; the tool flips
`learner_outcome_measured=true` for that cohort only, and the
result is logged with n, means, gains, and caveats verbatim.
