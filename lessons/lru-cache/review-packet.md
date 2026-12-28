# Review packet: How an LRU cache evicts

- slug: `lru-cache`
- engine: Diagram
- mode: Interactive
- manifest sha256: `6772a9a3925ccaa0420d63344405fbfb28a55e3e6dc0f6a0e6180f55ff9e90a3`
- evidence release-ready: false

## Steps

1. **A small fast shelf** — The cache holds a few keys; everything else lives in slow storage.
   - narration: A cache is a small, fast shelf in front of slow storage. It can only hold a few keys, so every arrival forces a choice.
   - claims: lru-def
2. **Hits and misses** — A request for a resident key is a hit; anything else is a miss.
   - narration: Ask for a key already on the shelf and that is a hit. Ask for anything else and it is a miss: fetch it, then shelve it.
   - claims: lru-def
3. **Recency is the ranking** — Every touch moves a key to the most-recently-used end.
   - narration: LRU ranks keys by recency. Each hit promotes its key to the front, so the back of the strip is always the stalest key.
   - claims: lru-def
4. **Eviction** — When the shelf is full, the least recently used key leaves.
   - narration: When a miss arrives at a full shelf, the least recently used key is evicted to make room. Watch the eviction count.
   - claims: lru-def
5. **Locality saves you** — Real workloads re-ask for a hot set; LRU keeps it resident.
   - narration: Real workloads have locality: a small hot set gets most of the requests. Raise locality and the hit rate climbs, because the hot keys never go stale.
   - claims: lru-def
6. **Capacity vs locality** — A bigger shelf helps most when locality is weak.
   - narration: Capacity and locality trade off. With weak locality even a roomy cache thrashes; with strong locality a tight cache already hits most requests. Try both variants.
   - claims: lru-def

## Claims

- `lru-def` LRU evicts the least recently used entry when the cache is full; hits promote entries to most-recently-used. (source: Standard cache replacement policy definition (teaching model); excerpt: DRAFT — unpinned; assumption: Request trace is a deterministic teaching trace (240 requests, 8 keys, 3-key hot set), not measured workload data.)

## Challenge

Reach a hit rate of at least 70% — capacity and locality are both yours. (output `hitRate` in [70, 100])

## Verifier 1 — concept, evidence, physics (fresh context)

You did not write this lesson. Check every material number against the claims and their pinned excerpts; flag unsupported claims, wrong causality between steps, and a challenge that is unreachable or pre-solved. Recompute model outputs at defaults and at one held-out input. Report defects with step/claim ids; do not edit files.

## Verifier 2 — visual design (fresh context)

Open the built HTML and the light/dark screenshots. Check: subject and result visible together, controls change the model visibly, callout limits (spatial ≤2, diagram ≤1), palette discipline (monochrome structure, accents only for focus), phone portrait layout, no blank or clipped regions. Report defects with screenshots; do not edit files.

## Gate checklist

- [ ] `visualize check` all gates green
- [ ] `cargo test --workspace` green (replay + held-out cases)
- [ ] Built HTML ≤ 1.5 MB, opens offline
- [ ] Phone-verified live on a real device (screenshot)
- [ ] Both verifiers reported, defects fixed or explicitly accepted
