// The shipped policy of storage tiers: BY LAST USE. A program kept as data, run through `codemode.view`; the Owner's
// own policy (named by the Setting `storage.policy`, a kept record) stands in its place, and may go further.
//
// It is handed `input`, JSON text: the knobs `cool_after_days`, `smallest_bytes` and `early_share` (percent), the
// tiers' names readiest first (with the stand-in `warm` in place when `storage.tiers` omits it), each place's `size`
// and `fill` in bytes, and the things of one page, each with its number `n`, `kind`, `bytes`, `age_ms`, `unused_ms`
// (since its last use), `world`, `project`, `tier` and `places`. It ends by `finish(text)`: a JSON list of `[n, tier]`,
// a tier for each thing it wants moved. It is not handed the pins: they stand over what it names.
//
// 1. A large file or a long body (as many bytes as `smallest_bytes`, or more) unused for `cool_after_days` goes
//    cool. Nothing goes cold: only a person's act puts a thing there.
// 2. A place whose fill reaches `early_share` of its size is near its end, and the policy runs early there: it lets
//    go of what is in that place, caches first (a thing made from rows, which is made again from them), then the
//    longest unused, until the fill is under the share. Out of memory a thing goes warm; in the folder it is packed
//    harder (cool), and its bytes are counted as they are not packed: no packed size is known before it is packed.
//    It STOPS BEFORE THE WORD INDEX: no rule of this policy lets go of the lists of words or of the index's rows.

const asked = JSON.parse(input);
const day = 24 * 60 * 60 * 1000;
const warmRank = asked.tiers.indexOf("warm");
const rank = (tier) => {
  const at = asked.tiers.indexOf(tier);
  return at < 0 ? (warmRank < 0 ? asked.tiers.length : warmRank) : at;
};
const readier = (tier, than) => rank(tier ?? "warm") < rank(than);
const wordIndex = (kind) =>
  kind === "memory.index.row" || kind === "memory.index.words" || kind.startsWith("memory.index.words.");
const large = (thing) => thing.bytes >= asked.smallest_bytes && !wordIndex(thing.kind);
const named = new Map();

for (const thing of asked.things) {
  const unused = thing.unused_ms >= asked.cool_after_days * day;
  if (large(thing) && unused && readier(thing.tier, "cool")) {
    named.set(thing.n, "cool");
  }
}

for (const space of asked.spaces) {
  let fill = space.fill;
  const near = () => space.size > 0 && fill * 100 >= space.size * asked.early_share;
  if (!near()) {
    continue;
  }
  const memory = space.place === "memory";
  const away = memory ? "warm" : "cool";
  const here = asked.things.filter(
    (thing) =>
      large(thing) &&
      !named.has(thing.n) &&
      readier(thing.tier, away) &&
      (memory ? thing.places.includes("memory") : !thing.places.includes("memory")),
  );
  const longest = (a, b) => b.unused_ms - a.unused_ms;
  const caches = here.filter((thing) => thing.made_from_rows).sort(longest);
  const rest = here.filter((thing) => !thing.made_from_rows).sort(longest);
  for (const thing of caches.concat(rest)) {
    if (!near()) {
      break;
    }
    named.set(thing.n, away);
    fill -= thing.bytes;
  }
}

finish(JSON.stringify([...named]));
