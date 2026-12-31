// Ambient globals for QuickJS pack verbs and Code Mode. No runtime imports.
// A pack source is the body of an async handler, not an ES module. For example:
//   const rows = await oneiron.call<{name: string}[]>("pack.list_verbs", null);
//   finish({ verb, count: rows.length });

declare namespace Oneiron {
    type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
    /** UTF-8 arguments, without the Gate's authority frame. */
    type Input = string;
    /** Strings pass through. Other values are written as JSON, a verb's typed answer among them. */
    type Output = unknown;
    type VerbHandler = (input: Input, verb: string) => Promise<void>;

    interface Refusal extends Error {
        readonly name: "Denied";
        readonly word: string;
    }

    interface SDK {
        /** Only named imports. The Gate judges each invocation separately.
         * Code Mode reports denials and holds as distinct rejected promises.
         * A pack's refused import stops the act; a held one suspends it. */
        call<T = Json>(verb: string, args?: Json, view?: "model"): Promise<T>;
        readonly clock: { now_unix_ms(): number };
        /** Deterministic guest data, not cryptographic randomness. */
        readonly random: { bytes(length: number): Uint8Array };
        readonly each: typeof each;
        readonly skill: typeof skill;
    }

    /** Any verb by its dotted name: `oneiron.notes.list(args)`. No type tells whether there is such
     * a verb or what it answers: the Gate judges the call. */
    interface Verb {
        <T = any>(args?: any, view?: "model" | "whole"): Promise<T>;
        readonly [name: string]: Verb;
    }
}

declare const oneiron: Oneiron.SDK & { readonly [name: string]: Oneiron.Verb };
declare const input: Oneiron.Input;
/** Present only in a sandboxed pack body. */
declare const verb: string;
/** Last call wins. Without finish, the guest's console output is its answer. */
declare function finish(value: Oneiron.Output): void;
/** Present only in Code Mode: the guide and the caller's verbs, one verb's fields, or the verbs some words find. */
declare function help(asked?: string | { path?: string; search?: string }): Promise<string>;

/** The items of a read, page after page, each page asked for only when the walk comes to it; `take` ends
 * the walk after so many items. A piece of bytes or text is one item. The read is a verb, its name, or
 * an async function that answers one page: a list, or an object with the list (`items`, `rows`, ...) and
 * the next cursor (`next`, `next_after` or `cursor`). The function is handed a cursor named `next` as the
 * one of `after`, `cursor`, `page`, `offset` and `from` that `args` or its own `{ ... }` names, else as
 * `after`. */
declare function each<T = any>(read: string | ((args: any) => Promise<any>), args?: object): AsyncIterable<T> & { take(limit: number): AsyncIterable<T> };
/** The skill in use under this name: what its verb or its program answers these arguments, or, of a skill
 * that calls nothing, `{ skill, text, intent, files }`. */
declare function skill<T = Oneiron.Json>(name: string, args?: Record<string, Oneiron.Json>): Promise<T>;

declare class Denied extends Error implements Oneiron.Refusal {
    constructor(word: string, message: string);
    readonly name: "Denied";
    readonly word: string;
}

declare class Held extends Error {
    constructor(word: string, message: string);
    readonly name: "Held";
    readonly word: string;
}
