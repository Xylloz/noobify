// Text that names someone or something (a knock's name, a member's, a song's title),
// as one line a person can read: no control characters, nothing invisible that hides
// or turns around what is around it (Unicode's format characters: right-to-left
// overrides, zero-width spaces and joiners, word joiners, and the like), no characters
// drawn as nothing at all, and none of the private ones fonts draw as anything they
// like (noobify's own icons, the host's crown among them). (A joiner between two emoji,
// which makes them one, stays.) The same as noobify's own `along::clean`.
const INVISIBLE = /[\p{Cc}\p{Co}\u2028\u2029\u034f\u115f\u1160\u17b4\u17b5\u3164\uffa0]|[\p{Cf}--[\u200d]]|(?<!\p{Extended_Pictographic}\p{M}*)\u200d|\u200d(?!\p{Extended_Pictographic})/gv;
// B1: cap generic combining diacritical blocks (Zalgo) at 2 marks in a row, and any
// other combining-mark run at 5 so Hindi, Burmese, Hebrew, Arabic, and Tibetan words
// with 3+ script marks stay completely intact.
const EXCESS_GENERIC_MARKS = /[\u0300-\u036F\u1AB0-\u1AFF\u1DC0-\u1DFF\u20D0-\u20FF\uFE20-\uFE2F]{3,}/gu;
const EXCESS_OTHER_MARKS = /\p{M}{6,}/gu;

export const clean = (s, most = 64) =>
  [
    ...String(s || "")
      .replace(/[\t\n\v\f\r]+/g, " ")
      .replace(INVISIBLE, "")
      .replace(EXCESS_GENERIC_MARKS, (m) => [...m].slice(0, 2).join(""))
      .replace(EXCESS_OTHER_MARKS, (m) => [...m].slice(0, 5).join(""))
      .replace(/\s+/g, " ")
      .trim(),
  ]
    .slice(0, most)
    .join("")
    .trim();
