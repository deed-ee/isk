# First-error versus batch feedback

Run `python3 benchmarks/repair/compare.py` from the repository root for a
local scripted reference. The policy repairs only names mentioned in errors.
Both arms must reach the exact corrected fixture and pass its native test.

For the optional [IONOS Model Hub](https://docs.ionos.com/cloud/ai/ai-model-hub/how-tos/text-generation)
pilot, set `IONOS_API_TOKEN` locally and choose an available chat model ID:

```sh
python3 benchmarks/repair/compare.py --model "$IONOS_MODEL" --pairs 2 > repair.jsonl
```

This sends the fixed refund fixture and compiler feedback to IONOS. Each
pair uses fresh histories and at most six billed requests (256 output tokens
each); order alternates. Keep every JSON line, including failures, alongside
the git revision. Compare verified outcomes first, then attempts, elapsed
time and reported usage. HTTP errors stop the run; incomplete pairs are not
wins. The model sees all source in both arms and may fix everything in one
turn. Batch feedback includes suggested edits, so this compares workflows
rather than isolating diagnostic count. One constrained spelling task cannot
establish general maintenance-agent performance.
