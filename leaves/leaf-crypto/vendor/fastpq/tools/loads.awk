# Rewrites compiled x86-64 code (AT&T syntax) so that words go from memory to general registers and flags only through a vector
# register (README, Loads in compiled code). It takes one of xmm15 to xmm8 that the function does not name, and r11 or r10 in place
# of a memory operand. If neither of these is free, or the instruction is not listed here, it stays and an lfence follows it.
# The functions of ML-DSA verification see no secret and stay as they are.
# fixed=1: gcc was given -ffixed-r11 -ffixed-xmm15, and still uses r11 to probe the stack.
function stop(why) { print "loads.awk: " why > "/dev/stderr"; failed = 1; exit 1 }
function fetch(from, size, to) {
  if (size == "q") return "\tvmovq\t" from ", " x "\n\tvmovq\t" x ", " to
  return "\t" (size == "l" ? "vmovd\t" from : "vpinsr" size "\t$0, " from ", " x) ", " x "\n\tvmovd\t" x ", " to
}
function rewrite(text, op, rest, n, part, at, i, size, spare, store, fenced) {
  sub(/[ \t]*#.*/, "", text)
  if (match(text, /^[0-9A-Za-z_.$]+:\t[a-z]/)) {
    rest = rewrite(substr(text, RLENGTH - 1))
    return rest == "" ? "" : substr(text, 1, index(text, ":")) "\n" rest
  }
  if (text !~ /^\t[a-z]/ || text ~ /^\t(data16|rex64|lea|call).*(tls|TLS)/) return "" # the linker edits these
  op = rest = text; sub(/^\t/, "", op); sub(/[ \t;].*/, "", op); sub(/^\t[a-z0-9]+[ \t;]*/, "", rest)
  fenced = text "\n\tlfence"
  if (op ~ /^leaveq?$/) return "\tvmovq\t(%rbp), " x "\n\tleaq\t8(%rbp), %rsp\n\tvmovq\t" x ", %rbp"
  if (op == "popq" && rest == "%rbp") return "\tvmovq\t(%rsp), " x "\n\tleaq\t8(%rsp), %rsp\n\tvmovq\t" x ", %rbp"
  if (op == "popq" && rest ~ /^%r/) return fetch("(%rsp)", "q", rest) "\n\tleaq\t8(%rsp), %rsp"
  if (op ~ /^rep/ && rest ~ /^(movs|stos|ret|nop)/ || op ~ /^(lea|nop|set|prefetch|j[^m]|movs[bwlq]$|stos)/ || text ~ /^\tor[ql]\t\$0, [0-9]*\(%rsp\)$/) return ""
  if (op ~ /^(lods|scas|cmps[bwlq]$|xlat|pop[wqf]*$|enter)/ || op ~ /^rep/ && rest ~ /^(lods|scas|cmps)|\(/) return fenced
  gsub(/, */, ",", rest)
  while (match(rest, /\([^) ]*,[^) ]*\)/)) { # commas within an address become blanks for the split
    part[1] = substr(rest, RSTART, RLENGTH); gsub(/,/, " ", part[1])
    rest = substr(rest, 1, RSTART - 1) part[1] substr(rest, RSTART + RLENGTH)
  }
  n = split(rest, part, ",")
  for (i = 1; i <= n; i++) { gsub(/ /, ",", part[i]); if (part[i] !~ /^\*?[$%{]/ || part[i] ~ /%[fg]s:/) at = i }
  if (!at || at == n && op ~ /^mov[bwlq]$/) return "" # no memory operand, or a store
  if (rest ~ /%([xyz]mm|k[0-7])/) return op ~ /^v?(ptest|testp|u?comis|pcmp[ei]str|cvtt?s[sd]2u?si)/ ? fenced : ""
  if (op ~ /^(call|jmp|notrack)/) {
    if (rest !~ /\*/) return ""
    spare = op ~ /^call/ || rest ~ /@GOT/ ? "%r11" : general # r11 is free where a function is entered
    if (!spare || op == "notrack") stop("cannot rewrite " text)
    return fetch(substr(part[1], 2), "q", spare) "\n\t" op "\t*" spare
  }
  if (op ~ /^mov[sz][bwl][wlq]$/) size = substr(op, 5, 1)
  else if (op ~ /^(cmov|sarx|shrx|shlx|rorx|andn|bzhi|tzcnt|lzcnt|popcnt)/) size = part[n] ~ /^%(e|r[0-9]+d)/ ? "l" : part[n] ~ /^%r([a-z]|[0-9]+$)/ ? "q" : ""
  else if (op ~ /^(mov|add|adc|sub|sbb|and|or|xor|cmp|test|inc|dec|neg|not|sh[lr]|sa[lr]|ro[lr]|i?mul|i?div|push)[bwlq]$/ || op ~ /^bt[crs]?[wlq]$/ && part[1] ~ /^\$/) size = substr(op, length(op))
  if (!size || rest ~ /%[a-d]h|@(got)?tp|@GOTTP/) return fenced
  if (op ~ /^mov[lq]$/) return fetch(part[1], size, part[2])
  if (op ~ /^movz.[lq]$/) return "\tvpinsr" size "\t$0, " part[1] ", " x ", " x "\n\tvpextr" size "\t$0, " x ", " part[2]
  if (op ~ /cnt/) return fetch(part[1], size, part[2]) "\n\t" op "\t" part[2] ", " part[2]
  if (!general) return fenced
  spare = general (size == "q" ? "" : size == "l" ? "d" : size)
  store = at == n && op !~ /^(cmp|test|bt[wlq]|push|i?mul|i?div)/ ? "\n\tmov" size "\t" spare ", " part[at] : ""
  text = fetch(part[at], size, general (size == "q" ? "" : "d")) "\n\t" op "\t"
  for (i = 1; i <= n; i++) text = text (i > 1 ? ", " : "") (i == at ? spare : part[i])
  return text store
}
function flush(i, new) {
  general = !("r11" in named) ? "%r11" : !fixed && !("r10" in named) ? "%r10" : ""
  for (i = 15; ("mm" i) in named; i--) if (fixed || i == 8) stop("no free vector register")
  x = "%xmm" i
  for (i = 1; i <= lines; i++) { new = public ? "" : rewrite(line[i]); print (new == "" ? line[i] : new) }
  lines = public = 0; split("", named)
}
{ line[++lines] = $0 }
/^_?((read|row_of_w1|verify|verify_kept)(44|65|87)|unpack_hints|fastpq_mldsa.._(verify|prepare_pk)[a-z0-9_]*)[.:]/ { public = 1 }
/^[^ \t#]*(\.cold|\.__part\.|\.eh)[.0-9]*:/ && !fixed { stop("a function in several parts") }
split($0, word, /[\t, ]+/) && word[2] ~ /^v?(pxor|xorps)$/ && word[3] == word[4] && (word[5] == "" || word[5] == word[3]) { next } # cleared, as at a return
!(fixed && /^\t(leaq\t-[0-9]+\(%rsp\), %r11|cmpq\t%r11, %rsp)$/) {
  for (rest = $0; match(rest, /%(r1[01]|[xyz]mm[0-9]+)/); rest = substr(rest, RSTART + RLENGTH)) {
    name = substr(rest, RSTART + 1, RLENGTH - 1); sub(/^[xyz]/, "", name); named[name]
  }
}
/^\t\.size\t|-- End function/ { flush() }
END { if (!failed) flush() }
