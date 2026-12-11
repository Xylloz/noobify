// House Radio station manifests — PLACEHOLDERS ONLY.
//
// IMPORTANT: The owner MUST replace these placeholder entries with approved track IDs
// and set `placeholder: false` (or supply an approved manifest) before any station can
// go live. HouseRadioStation refuses to start on any manifest containing placeholders.

export const DEFAULT_RADIO_MANIFEST = Object.freeze({
  version: 1,
  approved: false,
  stations: [
    {
      id: "chill",
      title: "Chill / Study Lo-Fi",
      tag: "chill",
      tracks: [
        { placeholder: true, name: "PLACEHOLDER Chill Track 1", artists: "Owner To Pick", duration_ms: 180_000, yt_id: "PLACEHOLDER_CHILL_01" },
        { placeholder: true, name: "PLACEHOLDER Chill Track 2", artists: "Owner To Pick", duration_ms: 210_000, yt_id: "PLACEHOLDER_CHILL_02" },
      ],
    },
    {
      id: "house",
      title: "House / Club",
      tag: "house",
      tracks: [
        { placeholder: true, name: "PLACEHOLDER House Track 1", artists: "Owner To Pick", duration_ms: 240_000, yt_id: "PLACEHOLDER_HOUSE_01" },
        { placeholder: true, name: "PLACEHOLDER House Track 2", artists: "Owner To Pick", duration_ms: 220_000, yt_id: "PLACEHOLDER_HOUSE_02" },
      ],
    },
    {
      id: "hiphop",
      title: "Hip-Hop",
      tag: "hiphop",
      tracks: [
        { placeholder: true, name: "PLACEHOLDER Hip-Hop Track 1", artists: "Owner To Pick", duration_ms: 195_000, yt_id: "PLACEHOLDER_HIPHOP_01" },
        { placeholder: true, name: "PLACEHOLDER Hip-Hop Track 2", artists: "Owner To Pick", duration_ms: 205_000, yt_id: "PLACEHOLDER_HIPHOP_02" },
      ],
    },
    {
      id: "citypop",
      title: "City Pop / Late Night",
      tag: "citypop",
      tracks: [
        { placeholder: true, name: "PLACEHOLDER City Pop Track 1", artists: "Owner To Pick", duration_ms: 230_000, yt_id: "PLACEHOLDER_CITYPOP_01" },
        { placeholder: true, name: "PLACEHOLDER City Pop Track 2", artists: "Owner To Pick", duration_ms: 215_000, yt_id: "PLACEHOLDER_CITYPOP_02" },
      ],
    },
    {
      id: "phonk",
      title: "Phonk / High Energy",
      tag: "phonk",
      tracks: [
        { placeholder: true, name: "PLACEHOLDER Phonk Track 1", artists: "Owner To Pick", duration_ms: 160_000, yt_id: "PLACEHOLDER_PHONK_01" },
        { placeholder: true, name: "PLACEHOLDER Phonk Track 2", artists: "Owner To Pick", duration_ms: 175_000, yt_id: "PLACEHOLDER_PHONK_02" },
      ],
    },
  ],
});
