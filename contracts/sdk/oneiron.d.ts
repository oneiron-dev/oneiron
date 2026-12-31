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
    }
}

declare const oneiron: Oneiron.SDK;
declare const input: Oneiron.Input;
/** Present only in a sandboxed pack body. */
declare const verb: string;
/** Last call wins. Without finish, the guest's console output is its answer. */
declare function finish(value: Oneiron.Output): void;
/** Present only in Code Mode: the guide and the caller's verbs, one verb's fields, or the verbs some words find. */
declare function help(asked?: string | { path?: string; search?: string }): Promise<string>;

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
