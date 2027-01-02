// each(verb, args) gives the items of a paged read one by one; skill(name, args) runs the skill in
// use under a name. fenced_js.rs puts this text before the SDK of a program that names one of them.

// How each paged read of the catalogue goes on. A dot in a key goes one level down.
// inKey    the argument that the cursor goes back in as
// outKey   the field that the next cursor comes out of
// listKey  the field of the page's items; null: the answer is itself the list. A field named bytes
//          or text is one piece of a whole, and is given as it came
// kind     token: outKey is the next inKey. count: inKey counts what was given so far, up to outKey,
//          the total; null: up to an empty page. piece: as count, of a read that refuses a stretch
//          past the end: asked for no bytes first, it tells the total. last: the next inKey is
//          outKey of the page's last item. step: as token, and every call after the first says
//          step "Continue". once: one call answers everything
// first    what the first call says where the caller does not, among it the size of a page that the
//          verb must be told; null: the verb takes nothing
// with     what is different in a call that names this argument
const __PAGED_VERBS = Object.freeze({
    __proto__: null,
    "app.row.query": {
        inKey: "resume_cursor", outKey: "status.PausedOverFuel.resume_cursor", listKey: "value", kind: "token"
    },
    "app.stream.read": { inKey: "after_seq", outKey: "seq", listKey: "value", kind: "last" },
    "artifacts.list": { inKey: "after", outKey: "file", listKey: null, kind: "last", first: { count: 100 } },
    "artifacts.read": { inKey: "from", outKey: "total", listKey: "bytes", kind: "count", first: { from: 0 } },
    "artifacts.serve": { inKey: "from", outKey: "total", listKey: "bytes", kind: "count", first: { from: 0 } },
    "artifacts.tree.read": { inKey: "from", outKey: "total", listKey: "bytes", kind: "count", first: { from: 0 } },
    "checkin.erase_entries": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "checkin.open_asks": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "checkin.own_held_acts": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "codemode.calls.read": {
        inKey: "from", outKey: "total", listKey: "entries", kind: "count", first: { from: 0, count: 100 }
    },
    "codemode.result.read": {
        inKey: "from", outKey: "total", listKey: "bytes", kind: "count", first: { from: 0, len: 65536 }
    },
    "compute.exec.read": {
        inKey: "from", outKey: "out_len", listKey: "out", kind: "count", first: { v: 1, from: 0, len: 65536 }
    },
    "compute.leases.list": {
        inKey: "after", outKey: "lease", listKey: "leases", kind: "last", first: { v: 1, open_only: false }
    },
    "consolidate.conflict.page": {
        inKey: "after", outKey: "next", listKey: "markers", kind: "token", first: { limit: 100 }
    },
    "consolidate.strength.page": {
        inKey: "after", outKey: "next", listKey: "rows", kind: "token", first: { limit: 100 }
    },
    "dispatch.inbox": { inKey: "cursor", outKey: "cursor", listKey: "wakes", kind: "token" },
    "extract.owed.page": {
        inKey: "after", outKey: "next", listKey: "spans", kind: "token", first: { limit: 100 }
    },
    "feedback.list": { inKey: "after", outKey: "next", listKey: "items", kind: "token", first: { limit: 100 } },
    "fold.output.read": {
        inKey: "from", outKey: "total", listKey: "bytes", kind: "count", first: { from: 0, len: 65536 }
    },
    "gpu.box.history": {
        inKey: "offset", outKey: "next", listKey: "accounts", kind: "token", first: { offset: 0, limit: 100 }
    },
    "gpu.box.retire.read": {
        inKey: "offset", outKey: null, listKey: null, kind: "count", first: { offset: 0, limit: 100 }
    },
    "gpu.box.retire.work": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "gpu.machine.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "gpu.machine.pick": {
        inKey: "offset", outKey: "count", listKey: "candidates", kind: "count", first: { offset: 0, limit: 100 }
    },
    "gpu.order.history": { inKey: "after", outKey: "next", listKey: "entries", kind: "token" },
    "gpu.order.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "gpu.output.read": {
        inKey: "from", outKey: null, listKey: "outputs", kind: "once", first: { from: 0, len: 65536 },
        with: { name: { outKey: "outputs.0.2.bytes", listKey: "bytes", kind: "piece" } }
    },
    "gpu.report.page": {
        inKey: "after", outKey: "next", listKey: "items", kind: "token", first: { limit: 64 }
    },
    "gpu.unknown_box.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "grant.hosted_guests": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "lens.list": { inKey: "after", outKey: "version", listKey: "versions", kind: "last" },
    "lens.slots": { inKey: "after", outKey: "version", listKey: "slots", kind: "last" },
    "line.spend": {
        inKey: "after", outKey: "next", listKey: "entries", kind: "token", first: { size: 100 }
    },
    "loop.steps": { inKey: "from", outKey: "next", listKey: "steps", kind: "token", first: { from: 0 } },
    "machine.read": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "memory.read_document_at": { inKey: "offset", outKey: "next_offset", listKey: "text", kind: "token" },
    "memory.search": { inKey: null, outKey: null, listKey: null, kind: "once" },
    "notes.edit_request.list": {
        inKey: "after", outKey: "request", listKey: null, kind: "last", first: { count: 100 }
    },
    "notes.find": { inKey: null, outKey: null, listKey: null, kind: "once" },
    "notes.list": { inKey: null, outKey: null, listKey: null, kind: "once" },
    "notes.suggestion.list": {
        inKey: "after", outKey: "suggestion", listKey: null, kind: "last", first: { count: 100 }
    },
    "pack.list_verbs": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "program.read": {
        inKey: "output.from", outKey: "job.output.next", listKey: "job.output.text", kind: "token",
        first: { output: { from: 0, len: 65536 } }
    },
    "provider.daytona.account.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "provider.gcp.account.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "provider.modal.account.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "recall.step": { inKey: "handle", outKey: "handle", listKey: "rows", kind: "step" },
    "rented.gce.account.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "room.threads": { inKey: "after", outKey: "next", listKey: "threads", kind: "token" },
    "schedule.read_due": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "scope.read_rooms": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "seatattach.wakes.take": {
        inKey: "cursor", outKey: "cursor", listKey: "wakes", kind: "token", first: { cursor: 0 }
    },
    "setting.list": { inKey: null, outKey: null, listKey: null, kind: "once", first: null },
    "skills.list": { inKey: null, outKey: null, listKey: null, kind: "once" },
    "talk.read.replies": { inKey: "after", outKey: "next_after", listKey: "replies", kind: "token" },
    "talk.read.room": {
        inKey: "after", outKey: "next_after", listKey: "turns", kind: "token",
        with: { limit: { listKey: "turn_headers" } }
    },
    "talk.read.session": {
        inKey: "after", outKey: "next", listKey: "messages", kind: "token",
        with: { binding: { inKey: "offset", listKey: "bytes" } }
    },
    "talk.read.thread": { inKey: "after", outKey: "next_after", listKey: "turns", kind: "token" },
    "talk.read.turn_file": { inKey: "from", outKey: "total", listKey: "bytes", kind: "count", first: { from: 0 } },
    "talk.read.turn_models": { inKey: "after", outKey: "next_after", listKey: "turns", kind: "token" },
    "talk.relay.read": { inKey: "page", outKey: "next", listKey: "items", kind: "token" },
    "tasks.list": { inKey: "after", outKey: "next", listKey: "tasks", kind: "token", first: { count: 100 } },
    "tasks.tree": { inKey: "after", outKey: "next", listKey: "tasks", kind: "token" },
    "tasks.tries": {
        inKey: "page.after", outKey: "next", listKey: "entries", kind: "token",
        first: { page: { count: 100 } }
    },
    "train.result.file": {
        inKey: "from", outKey: "file.bytes", listKey: "bytes", kind: "piece", first: { from: 0, len: 65536 }
    },
    "vault.receipts": { inKey: "after", outKey: "next", listKey: "receipts", kind: "token" }
});

const __helpers = (() => {
    const LISTS = [
        "items", "rows", "turns", "notes", "receipts", "entries", "results", "hits", "messages",
        "tasks", "events", "verdicts", "skills"
    ];
    const CURSORS = ["after", "cursor", "page", "offset", "from"];
    const at = (value, path) =>
        path.split(".").reduce((held, key) => held === null ? null : held?.[key], value);
    const put = (value, [key, ...rest], cursor) =>
        ({ ...value, [key]: rest.length ? put(value?.[key], rest, cursor) : cursor });
    // What tells one call from another. Two cards of the same bytes differ in their number alone.
    const mark = page => JSON.stringify(page).replace(/"bytes:\d+:/g, "");

    // A refusal inside a helper is told at the program's line that called the helper.
    const told = (site, e) => {
        const from = __sites.get(e);
        if (from) __sites.set(e, { ...from, stack: site.stack });
        return e;
    };

    // The verb a function calls: an oneiron.<...> path says it, and a caller of the program's own
    // surface has it in its text.
    const verbOf = fn => fn[__verbSym]
        ?? /globalThis\.__callVerb\(\s*["']([^"']+)["']/.exec(Function.prototype.toString.call(fn))?.[1];

    // The names that a function takes out of its argument: of ({ cursor, size = 9 }) => ..., the text in the braces.
    const taking = fn =>
        /^(?:async\s+)?(?:function\s+)?[\w$]*\s*\(\s*\{([^}]*)\}/.exec(Function.prototype.toString.call(fn))?.[1] ?? "";

    // The items of a page, and how far they carry a count; undefined where the reply has no such list. Bytes asked
    // for in base64 stand beside an empty list of them.
    const taken = (reply, listKey) => {
        const held = listKey ? at(reply, listKey) : reply;
        if (held === null) return { items: [], moved: 0 };
        if (/(^|\.)(bytes|text)$/.test(listKey)) {
            const base64 = reply[`${listKey}_b64`];
            if (base64) return { items: [base64], moved: Math.floor(base64.replace(/=+$/, "").length * 3 / 4) };
            return held === undefined ? undefined : { items: held.length ? [held] : [], moved: held.length };
        }
        return Array.isArray(held) ? { items: held, moved: held.length } : undefined;
    };

    // How a reply goes on that no row tells of: its first list of a known name, else its only list, and its
    // next cursor. A cursor named next goes back in as the argument that the caller's args name for it, else as
    // the one that the function takes, else as after. A function that is no verb and answers no cursor goes on
    // by the number its args hold.
    const guess = (reply, page, verb, target) => {
        if (reply === null || Array.isArray(reply)) return { listKey: null, kind: "once" };
        const lists = Object.keys(reply).filter(key => Array.isArray(reply[key]));
        const listKey = LISTS.find(key => lists.includes(key)) ?? (lists.length === 1 ? lists[0] : undefined);
        const token = (inKey, outKey) => ({ inKey, outKey, listKey, kind: "token" });
        if (reply.next !== undefined) {
            const takes = verb ? [] : taking(target).split(/\W+/);
            const named = CURSORS.find(key => page?.[key] !== undefined) ?? CURSORS.find(key => takes.includes(key));
            return token(named ?? "after", "next");
        }
        const next = CURSORS.find(key => reply[`next_${key}`] !== undefined);
        if (next) return token(next, `next_${next}`);
        if (reply.cursor !== undefined) return token("cursor", "cursor");
        const counted = verb ? undefined : ["page", "offset", "from"].find(key => typeof page?.[key] === "number");
        if (counted === "page") return { inKey: "page", outKey: null, listKey, kind: "page" };
        if (counted) return { inKey: counted, outKey: "total", listKey, kind: "count" };
        return { listKey, kind: "once" };
    };

    // What the call after `page` says, going by what the first one said; undefined where there is none.
    const following = ({ inKey, outKey, kind }, reply, { items, moved }, page, first) => {
        if (kind === "once") return undefined;
        const out = outKey ? at(kind === "last" ? items.at(-1) : reply, outKey) : undefined;
        let cursor = out;
        if (kind === "count" || kind === "page" || kind === "piece") {
            if (moved === 0 && kind !== "piece") return undefined;
            cursor = (at(page, inKey) ?? 0) + (kind === "page" ? 1 : moved);
            if (typeof out === "number" && cursor >= out) return undefined;
        }
        if ((cursor ?? false) === false || cursor.length === 0) return undefined;
        const next = put(first, inKey.split("."), cursor);
        if (kind === "step") next.step = "Continue";
        if (kind === "piece") next.len = Math.min(first.len, out - cursor);
        return next;
    };

    const each = (target, args) => {
        const site = new Error();
        const named = typeof target === "string";
        if (!named && typeof target !== "function")
            throw new TypeError("each takes a verb, its name, or an async function that answers one page");
        const verb = named ? target : verbOf(target);
        const call = named ? page => __callVerb(target, page) : page => target(page && { ...page });
        let row = __PAGED_VERBS[verb];
        const asked = Object.keys(row?.with ?? {}).find(key => (args?.[key] ?? null) !== null);
        if (asked) row = { ...row, ...row.with[asked] };
        const first = row?.first === null ? null : { ...row?.first, ...(args || {}) };

        const walk = async function* (limit) {
            let left = Math.floor(limit);
            if (!(left > 0)) return;
            const said = new Set();
            let page = row?.kind === "piece" ? { ...first, len: 0 } : first;
            // A call made twice would go round and round. A handle of recall.step can be megabytes long:
            // of those calls only the last is kept.
            while (page !== undefined && !said.has(mark(page))) {
                if (row?.kind === "step") said.clear();
                said.add(mark(page));
                let reply;
                try { reply = await call(page) ?? null; }
                catch (e) { throw verb ? told(site, e) : e; }
                const how = row && taken(reply, row.listKey) ? row : guess(reply, page, verb, target);
                const got = taken(reply, how.listKey);
                if (!got) {
                    const fields = typeof reply === "object" ? Object.keys(reply).join(", ") : typeof reply;
                    site.message = `each found no list of items in the answer of ${verb ?? "its function"}: ${fields}`;
                    throw site;
                }
                for (const item of got.items) {
                    yield item;
                    if (--left < 1) return;
                }
                if (reply?.more === false || reply?.has_more === false) return;
                page = following(how, reply, got, page, first);
            }
        };
        return Object.freeze({
            [Symbol.asyncIterator]: () => walk(Infinity),
            take: limit => Object.freeze({ [Symbol.asyncIterator]: () => walk(limit) })
        });
    };

    // The call block of a skill's front matter. A line holds a key and its value, which is JSON where it reads as
    // JSON, else its text; a key with no value holds the lines further in.
    const callOf = text => {
        const front = /^---\r?\n([^]*?)\r?\n---[ \t]*(?:\r?\n|$)/.exec(text ?? "")?.[1] ?? "";
        const top = {};
        const open = [{ indent: -1, map: top }];
        for (const line of front.split(/\r?\n/)) {
            const [, before, key, said] = /^(\s*)([^\s:#][^:]*?)\s*:\s*(.*?)\s*$/.exec(line) ?? [];
            if (key === undefined) continue;
            while (open.at(-1).indent >= before.length) open.pop();
            const { map } = open.at(-1);
            // A line further in than a value is more of that value.
            if (!map) continue;
            let value = {};
            if (said) try { value = JSON.parse(said); } catch { value = said; }
            map[key] = value;
            open.push({ indent: before.length, map: said ? null : value });
        }
        return FITS.object(top.call) ? top.call : {};
    };

    const FITS = {
        __proto__: null,
        string: value => typeof value === "string",
        number: Number.isFinite,
        integer: Number.isInteger,
        boolean: value => typeof value === "boolean",
        array: Array.isArray,
        object: value => typeof value === "object" && value !== null && !Array.isArray(value)
    };

    // Holds the arguments to what a skill declares of them. That is a map of names to words, where a ? at the end of
    // a word lets the argument be left out, or the JSON Schema of an object. What says more than a word is held to
    // being a list or an object; a word that is not known here is held to nothing but being there.
    const check = (declared, args, fail) => {
        if (!FITS.object(declared)) return;
        const { type: whole, properties, required } = declared;
        const schema = FITS.object(properties) || (whole === "object" && Object.keys(declared).length === 1);
        for (const [name, said] of Object.entries(schema ? properties ?? {} : declared)) {
            const map = FITS.object(said);
            const word = map ? said.type ?? (schema ? "any" : "object") : Array.isArray(said) ? "array" : said;
            const type = String(word).replace(/\?$/, "");
            const free = schema
                ? !required?.includes?.(name)
                : type !== word || (map && (said.required === false || said.optional === true));
            const value = args[name] ?? null;
            if (value === null && free) continue;
            if (value === null) fail(`needs its argument ${name} (${type})`);
            // A map in a map of names is a schema of the value or the fields of an object: it does not say which.
            const fits = (FITS[type]?.(value) ?? true) || (map && !schema && FITS.object(value));
            const kind = Array.isArray(value) ? "array" : typeof value;
            if (!fits) fail(`takes its argument ${name} as ${type}, not ${kind}`);
        }
    };

    // The text of UTF-8 bytes, a page at a time: the codec hands a long text back as a card.
    const textOf = async bytes => {
        if (typeof bytes === "string") return bytes;
        if (bytes.length === 0) return "";
        const card = bytes.handle ? bytes : await store(new Uint8Array(bytes));
        let text = "";
        for (let next = {}; next;) {
            const page = await slice(card, next);
            text += page.text;
            next = page.next;
        }
        return text;
    };

    // Runs a skill's own file as a program and gives what it finished with. codemode.execute reads that file itself,
    // as the caller, by the skill it is named: it refuses any code that is handed in beside a skill.
    const script = async (skill, reference, files, args, fail) => {
        const plain = path => path.replace(/^(?:\.\/)+/, "");
        if (!files.some(({ path }) => plain(path) === plain(reference)))
            fail(`names the file ${reference}, which is not among its files`);
        const run = await __callVerb("codemode.execute", {
            code: "",
            input: await __codec("encode", JSON.stringify(args)),
            source: { Skill: { skill } }
        });
        // A state that says more than its name is an object of one field: {Failed: {word}}.
        const [state, more] = typeof run.state === "string" ? [run.state] : Object.entries(run.state)[0];
        const output = await textOf(run.output ?? "");
        if (state !== "Finished") {
            const why = [`ended ${state}`, more?.word ?? more?.held, output, run.run && `run ${run.run}`];
            fail(why.filter(Boolean).join(": "));
        }
        try { return JSON.parse(output); } catch { return output; }
    };

    const skill = async (name, args) => {
        // Made here, before the first await, so that a failure names the program's own line.
        const site = new Error();
        const fail = why => {
            site.message = `skill "${name}" ${why}`;
            throw site;
        };
        const given = args ?? {};
        try {
            const listed = await __callVerb("skills.list", { name, states: ["InUse"], count: 10 });
            const found = listed.find(item => item.name === name && item.state === "InUse");
            if (!found) fail("is not in use or not found");
            const got = await __callVerb("skills.get", { skill: found.skill, text: true });
            const call = callOf(got.text);
            const files = got.files ?? [];
            check(call.arguments, given, fail);
            if (call.verb) return await __callVerb(call.verb, given);
            if (call.reference) return await script(found.skill, call.reference, files, given, fail);
            return { skill: got.seen, text: got.text, intent: got.intent ?? null, files };
        } catch (e) { throw told(site, e); }
    };

    return Object.freeze({ each, skill });
})();
