
    const [source, data] = await runnerStart();
    globalThis.Denied = class Denied extends Error {
        constructor(word, message) {
            super(message);
            this.name = "Denied";
            this.word = word;
        }
    };
    globalThis.Held = class Held extends Error {
        constructor(word, message) {
            super(message);
            this.name = "Held";
            this.word = word;
        }
    };
    {
        let held = null;
        globalThis.__callVerb = async (verb, input, view) => {
            const call = view === "model" ? [verb, input, view] : [verb, input];
            const [word, value, hold] = await runnerCall(call);
            if (hold === true) throw (held = new Held(word, value));
            if (word !== null) throw new Denied(word, value);
            return value;
        };
        const said = (e) => {
            const word = e instanceof Denied && !e.message.includes(e.word);
            return word ? `${e.name}: ${e.word}: ${e.message}` : String(e);
        };
        const AsyncFunction = (async () => {}).constructor;
        try {
            await new AsyncFunction("const input = arguments[0];\n" + source)(data);
        } catch (e) {
            if (held !== null && e === held) {
                await runnerHeld();
                throw e;
            }
            let told = false;
            try {
                finish(said(e));
                await runnerSaid();
                told = true;
            } catch {}
            throw told ? "told" : e;
        }
    }
