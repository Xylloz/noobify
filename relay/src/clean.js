// Text that names someone or something (a knock's name, a member's, a song's title),
// as one line a person can read: no control characters, nothing invisible that hides
// or turns around what is around it (Unicode's format characters: right-to-left
// overrides, zero-width spaces and joiners, word joiners, and the like), no characters
// drawn as nothing at all, and none of the private ones fonts draw as anything they
// like (noobify's own icons, the host's crown among them). (A joiner between two emoji,
// which makes them one, stays.) The same as noobify's own `along::clean`.
const INVISIBLE = /[\p{Cc}\p{Co}\u2028\u2029\u034f\u115f\u1160\u17b4\u17b5\u3164\uffa0]|[\p{Cf}--[\u200d]]|(?<!\p{Extended_Pictographic}\p{M}*)\u200d|\u200d(?!\p{Extended_Pictographic})/gv;
const EXCESS_MARKS = /\p{M}{3,}/gu;

export const clean = (s, most = 64) =>
  [
    ...String(s || "")
      .replace(/[\t\n\v\f\r]+/g, " ")
      .replace(INVISIBLE, "")
      .replace(EXCESS_MARKS, (m) => [...m].slice(0, 2).join(""))
      .replace(/\s+/g, " ")
      .trim(),
  ]
    .slice(0, most)
    .join("")
    .trim();
