const BUDGET_TOKENS = 4000;
const MAX_CHARS = 512;

function utf8ByteLen(s) {
  if (!/[^\x00-\x7F]/.test(s)) return s.length;
  let bytes = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) bytes += 1;
    else if (c < 0x800) bytes += 2;
    else if (c >= 0xD800 && c <= 0xDBFF && i + 1 < s.length) {
      const c2 = s.charCodeAt(i + 1);
      if (c2 >= 0xDC00 && c2 <= 0xDFFF) { bytes += 4; i++; }
      else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}

const STOP_EN = new Set(
  ("a about above after again all also an and any are aspects at based be been before being below between both brought but by can conversation conversations could currently did different do does during each else few for from further give going had has have he her here him his how i if in information into is it items its just list may me mention messages might mine months more most must my no nor not now of off on once only or order other our out over own past please progressed same shall she should so some specific still such summarize summary tell than that the their them then there these they this those through throughout time to too under up very walk want was we were what when where which who whom whose why will with would you your").split(" ")
);

const STOP_MULTI = new Set(
  ("que para como con por los las del una uno unos unas sobre este esta estos estas son fue ser hay sus mis nos les des une dans pour avec sur est sont pas plus tout mais aux qui quoi quel quelle der die das den dem ein eine einen einem einer und oder ist sind war wie wer was wo von mit auf für aus bei nach über под про что как для это или при без через после перед был была были быть его нее них наш ваш они она оно вы мы ты").split(" ")
);

const STOP_HIRA = new Set(
  ("について ですか ますか ました あります ありますか ください これまで いくら どこ いつ どの どれ だれ なに なん こと もの ため よう から まで より して いる ある する なる れる られる ている ていた でした ません 教えて わたし あなた それ これ あれ").split(" ")
);

const inp = JSON.parse(input);
const question = inp.question || "";
const rows = inp.rows || [];
const n = rows.length;

if (n === 0) {
  finish(JSON.stringify({ operations: [{ Cut: { rows: 0 } }], next: "Return" }));
} else {
  const hasCjkQ = /[\u3040-\u30FF\u3400-\u9FFF\uF900-\uFAFF]/.test(question);
  const hasNonAsciiWordQ = hasCjkQ || /[\u00C0-\u024F\u0370-\u052F\u0590-\u06FF\u0900-\u097F\uAC00-\uD7AF]/.test(question);
  const qLow = hasCjkQ && !/[A-Z\u00C0-\u00DE\u0410-\u042F]/.test(question) ? question : question.toLowerCase();
  const maxKws = hasCjkQ ? 8 : 12;

  const kws = [], seenK = new Set(), weakK = [];
  function addKw(w) {
    if (!w || seenK.has(w) || kws.length >= maxKws) return;
    seenK.add(w);
    kws.push(w);
  }

  if (!hasNonAsciiWordQ) {
    // Fast ASCII path: identical to locked English p128!
    const rawW = qLow.match(/[a-z0-9][a-z0-9'_-]*/g) || [];
    for (let i = 0; i < rawW.length; i++) {
      const w = rawW[i];
      if (w.length >= 3 && !STOP_EN.has(w)) addKw(w);
    }
  } else {
    // 1. Non-CJK Unicode words (Latin + accented + Cyrillic + Greek + Arabic + Hangul + digits)
    const rawW = qLow.match(/[a-z0-9\u00C0-\u024F\u0370-\u03FF\u0400-\u052F\u0590-\u06FF\u0900-\u097F\uAC00-\uD7AF][a-z0-9\u00C0-\u024F\u0370-\u03FF\u0400-\u052F\u0590-\u06FF\u0900-\u097F\uAC00-\uD7AF'_-]*/g) || [];
    for (let i = 0; i < rawW.length; i++) {
      const w = rawW[i];
      if (!/[^\x00-\x7F]/.test(w)) {
        if (w.length >= 3 && !STOP_EN.has(w)) addKw(w);
      } else if (w.length >= 2 && !STOP_MULTI.has(w)) {
        addKw(w);
      }
    }
    // 2. Katakana runs (>=2 chars: high-IDF loanwords/entities)
    const rawKata = question.match(/[\u30A0-\u30FF\u30FC]{2,}/g) || [];
    for (let i = 0; i < rawKata.length; i++) addKw(rawKata[i]);
    // 3. CJK Kanji/Han runs: prefer 2..5-char compounds, plus 2-char bigrams for long runs
    const rawHan = question.match(/[\u3400-\u9FFF\uF900-\uFAFF]+/g) || [];
    for (let i = 0; i < rawHan.length; i++) {
      const h = rawHan[i];
      if (h.length >= 2 && h.length <= 5) addKw(h);
      if (h.length >= 4) {
        for (let j = 0; j + 2 <= h.length && kws.length < maxKws; j += 2) addKw(h.slice(j, j + 2));
      } else if (h.length === 1) {
        weakK.push(h);
      }
    }
    // 4. Hiragana fallback only if primary keywords < 3
    if (kws.length < 3) {
      const rawHira = question.match(/[\u3040-\u309F]{3,}/g) || [];
      for (let i = 0; i < rawHira.length; i++) {
        if (!STOP_HIRA.has(rawHira[i])) weakK.push(rawHira[i]);
      }
    }
    for (let i = 0; i < weakK.length && kws.length < maxKws; i++) addKw(weakK[i]);
  }

  const K = kws.length;
  const bigrams = [];
  if (!hasCjkQ) {
    for (let i = 0; i + 1 < K; i++) bigrams.push(kws[i] + " " + kws[i + 1]);
  }

  const qEnts = [], seenE = new Set();
  if (!hasCjkQ) {
    const entRe = hasNonAsciiWordQ
      ? /(?:[A-Z\u00C0-\u00DE\u0410-\u042F][a-zA-Z0-9\u00C0-\u024F\u0410-\u044F'_-]{2,}|[0-9]+(?:\.[0-9]+)?%?)/g
      : /\b(?:[A-Z][a-zA-Z0-9_-]{2,}|[0-9]+(?:\.[0-9]+)?%?)\b/g;
    let em;
    while ((em = entRe.exec(question)) !== null && qEnts.length < 8) {
      const e = em[0].toLowerCase();
      if (e.length >= 2 && !STOP_EN.has(e) && !STOP_MULTI.has(e) && !seenE.has(e)) {
        seenE.add(e);
        qEnts.push(e);
      }
    }
  }

  const qNorm = qLow.replace(/\s+/g, " ").trim();
  const qTris = [], seenT = new Set();
  if (!hasCjkQ && qNorm.length >= 3) {
    const step = Math.max(1, Math.floor((qNorm.length - 2) / 8));
    for (let i = 0; i + 3 <= qNorm.length && qTris.length < 8; i += step) {
      const t = qNorm.slice(i, i + 3);
      if (!seenT.has(t)) { seenT.add(t); qTris.push(t); }
    }
  }

  const docLens = new Float64Array(n);
  const docTfs = new Array(n);
  const docFirstPos = new Array(n);
  const docTs = new Float64Array(n);
  const docBi = new Float64Array(n);
  const docEnt = new Float64Array(n);
  const poolDf = new Int32Array(K);
  let sumDl = 0.0;

  for (let i = 0; i < n; i++) {
    const txt = rows[i].text || "";
    // Skip QuickJS Unicode case-folding when query is pure CJK (massive fuel win!)
    const low = hasCjkQ ? txt : txt.toLowerCase();
    const dl = Math.max(1.0, txt.length / 5.5);
    docLens[i] = dl;
    sumDl += dl;

    const tf = new Int32Array(K);
    const fpos = new Int32Array(K);
    for (let k = 0; k < K; k++) {
      const kw = kws[k];
      const pos = low.indexOf(kw);
      fpos[k] = pos;
      if (pos !== -1) {
        poolDf[k]++;
        let cnt = 1;
        const p2 = low.indexOf(kw, pos + kw.length);
        if (p2 !== -1) {
          cnt = 2;
          if (low.indexOf(kw, p2 + kw.length) !== -1) cnt = 3;
        }
        tf[k] = cnt;
      }
    }
    docTfs[i] = tf;
    docFirstPos[i] = fpos;

    if (bigrams.length > 0) {
      let biHits = 0;
      for (let j = 0; j < bigrams.length; j++) if (low.indexOf(bigrams[j]) !== -1) biHits++;
      docBi[i] = biHits / bigrams.length;
    }
    if (qEnts.length > 0) {
      let entHits = 0;
      for (let j = 0; j < qEnts.length; j++) if (low.indexOf(qEnts[j]) !== -1) entHits++;
      docEnt[i] = entHits / qEnts.length;
    }
    if (qTris.length > 0) {
      const head = low.length > 512 ? low.slice(0, 512) : low;
      let th = 0;
      for (let j = 0; j < qTris.length; j++) if (head.indexOf(qTris[j]) !== -1) th++;
      docTs[i] = th / Math.sqrt(qTris.length * Math.max(1.0, Math.min(head.length, 256)));
    }
  }

  const avgdl = Math.max(1.0, sumDl / Math.max(1, n));
  const idf = new Float64Array(K);
  let totIdf = 0.0;
  for (let k = 0; k < K; k++) {
    const df = poolDf[k];
    idf[k] = Math.log((n - df + 0.5) / (df + 0.5) + 1.0);
    totIdf += idf[k];
  }
  const invTotIdf = 1.0 / Math.max(1e-6, totIdf);

  const bm25Arr = new Float64Array(n);
  const covArr = new Float64Array(n);
  const wSigArr = new Float64Array(n);
  const vSigArr = new Float64Array(n);
  const idxs = new Array(n);

  for (let i = 0; i < n; i++) {
    idxs[i] = i;
    const denomBase = 1.2 * (0.25 + (0.75 * docLens[i]) / avgdl);
    const tf = docTfs[i];
    let bm25 = 0.0, matchedIdf = 0.0;
    for (let k = 0; k < K; k++) {
      const f = tf[k];
      if (f > 0) {
        const wIdf = idf[k];
        matchedIdf += wIdf;
        bm25 += (wIdf * (f * 2.2)) / (f + denomBase);
      }
    }
    bm25Arr[i] = bm25;
    covArr[i] = matchedIdf * invTotIdf;
    const lg = rows[i].legs || {};
    wSigArr[i] = (lg.w && typeof lg.w.score === "number") ? lg.w.score : 0.0;
    vSigArr[i] = (lg.v && typeof lg.v.score === "number") ? lg.v.score : 0.0;
  }

  const byBm25 = idxs.slice().sort((a, b) => (bm25Arr[b] - bm25Arr[a]) || (a - b));
  const byW = idxs.slice().sort((a, b) => (wSigArr[b] - wSigArr[a]) || (a - b));
  const byV = idxs.slice().sort((a, b) => (vSigArr[b] - vSigArr[a]) || (a - b));
  const bm25Rank = new Int32Array(n), wRank = new Int32Array(n), vRank = new Int32Array(n);
  for (let rk = 0; rk < n; rk++) {
    bm25Rank[byBm25[rk]] = rk;
    wRank[byW[rk]] = rk;
    vRank[byV[rk]] = rk;
  }

  const scored = new Array(n);
  for (let i = 0; i < n; i++) {
    // Guarded bm25Rank: ONLY add when bm25Arr[i] > 0 (zero-keyword & cross-lingual safe!)
    const rrf =
      (bm25Arr[i] > 0.0 ? 1.0 / (21.0 + bm25Rank[i]) : 0.0) +
      (wSigArr[i] > 0.0 ? 0.9 / (21.0 + wRank[i]) : 0.0) +
      (vSigArr[i] > 0.0 ? 1.0 / (21.0 + vRank[i]) : 0.0);
    const txt = rows[i].text || "";
    const tokEst = Math.max(16.0, txt.length / 4.0);
    const density = 1.0 / Math.pow(tokEst, 0.18);
    const score =
      (18.0 * rrf +
        0.14 * bm25Arr[i] +
        1.35 * covArr[i] +
        0.55 * docBi[i] +
        0.45 * docEnt[i] +
        0.90 * docTs[i]) *
      density;
    scored[i] = { i, row: rows[i].n, score };
  }
  scored.sort((a, b) => (b.score - a.score) || (a.row - b.row));

  const limOut = Math.min(n, hasCjkQ ? 48 : 80);
  const rowCap = hasCjkQ ? Math.min(MAX_CHARS, 256) : MAX_CHARS;
  const outRows = new Array(limOut);
  for (let j = 0; j < limOut; j++) {
    const item = scored[j];
    const txt = rows[item.i].text || "";
    if (rowCap > 0 && txt.length > rowCap) {
      const fpos = docFirstPos[item.i];
      let bestSt = -1;
      let bestW = 0.0;
      const maxSt = txt.length - rowCap;
      const padLeft = hasCjkQ ? 48 : 128;
      for (let k = 0; k < K; k++) {
        const p = fpos[k];
        if (p < 0) continue;
        const st = Math.max(0, Math.min(maxSt, p - padLeft));
        const en = st + rowCap;
        let wsum = 0.0;
        for (let m = 0; m < K; m++) {
          const pm = fpos[m];
          if (pm >= st && pm < en) wsum += idf[m];
        }
        if (wsum > bestW) { bestW = wsum; bestSt = st; }
      }
      if (bestSt >= 0) {
        let st = bestSt;
        let en = Math.min(txt.length, bestSt + rowCap);
        if (st > 0 && txt.charCodeAt(st) >= 0xDC00 && txt.charCodeAt(st) <= 0xDFFF) st--;
        if (en < txt.length && txt.charCodeAt(en) >= 0xDC00 && txt.charCodeAt(en) <= 0xDFFF) en--;
        const fromB = utf8ByteLen(txt.slice(0, st));
        const toB = fromB + utf8ByteLen(txt.slice(st, en));
        if (toB > fromB) outRows[j] = { row: item.row, score: item.score, span: { from: fromB, to: toB } };
        else outRows[j] = { row: item.row, score: item.score };
      } else {
        // Zero lexical hit (e.g., cross-lingual vector hit): never blindly prefix-chop!
        outRows[j] = { row: item.row, score: item.score };
      }
    } else {
      outRows[j] = { row: item.row, score: item.score };
    }
  }

  finish(JSON.stringify({
    operations: [
      { Order: { rows: outRows } },
      { Pack: { tokens: BUDGET_TOKENS } },
      { Cut: { rows: limOut } }
    ],
    next: "Return"
  }));
}