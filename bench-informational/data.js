window.BENCHMARK_DATA = {
  "lastUpdate": 1798227454915,
  "repoUrl": "https://github.com/Ambiguous-Interactive/fortress-rollback",
  "entries": {
    "Fortress Rollback Informational Benchmarks": [
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "f6e0d99a5114c3ac67a4c69653948700230c1ba7",
          "message": "fix(hot-join): a coordinator's later abort concludes its stale pending attempt (#1108) (#1109)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1108, the optional follow-up from the review of #1107.\n\n## Problem\n\nA survivor holds a pending attempt `(h, F1)` from coordinator A, and A's\noutcome for it was lost. A then opens `(h', F2)` with `F2 > F1` and\naborts it. The survivor gets `JoinAborted{h', F2}` from A but no copy of\nthe `F2` directive. That abort only drew a warning.\n\nA serves one attempt at a time, and R3 (`abort_npeer_serve` raises\n`npeer_next_serve_min_frame` past every frame it served) makes its\nframes strictly increase. A later attempt's abort therefore proves `F1`\nconcluded.\n\nA reopened survivor kept sending waiting pings for `(h, F1)`. A's\nannouncer answers only the attempt it holds, so nothing answered them\nuntil A's next directive or the unheard close.\n\n## Fix\n\nThe mismatched arm of `handle_join_aborted_directive` now concludes the\npending attempt the way a strictly newer directive from the same\ncoordinator already does in `handle_reactivate_directive`. It applies\nonly when the sender is the pending attempt's coordinator and the frame\nis strictly higher:\n- **Reopened attempt:** closed by `close_unheard_reopened_attempt`. That\nuses the same commit-evidence check, restores the frozen slot or keeps\nit live accordingly, and records the closed attempt.\n- **Pre-reopen attempt:** dropped and recorded as a closed attempt, as a\nmatched abort would be. This survivor never acked it, so it aborted. The\nabort may name another slot, so its own #1090 record would not cover the\ndropped attempt's stale directive.\n- **Stream to the joiner:** without commit evidence,\n`close_unheard_reopened_attempt` now discards this survivor's unacked\nstream to the joiner, as the lifecycle abort does (#1074); both use\n`discard_unacked_joiner_stream`. This also covers the existing\ndirective-implied and unheard closes, which kept the stream growing\nacross the coordinator's retry backoff.\n\nA higher `JoinCommitted` needs no such arm. The coordinator commits only\nafter this survivor acked the later attempt, and that ack would have\nreplaced the pending one.\n\nThere is no new trust: the coordinator could already end its own attempt\nwith a matching `JoinAborted`.\n\n`npeer_survivor_ignores_mismatched_lifecycle_messages` staged a higher\nabort from the coordinator while its serve was still open, which the\nwire cannot produce (one serve at a time). Its stale-abort case now\nnames an earlier attempt, and a comment points to the new tests.\n\nThe CHANGELOG folds this into the #1084 / #1090 entry: 276 characters,\n24 entries. Two new violation sites take the baseline to 331.\n\n## Tests (red first)\n\n| Test | Case | On main |\n| --- | --- | --- |\n| `npeer_coordinators_higher_abort_closes_a_stale_reopened_attempt` | B\nreopened for attempt 1 (the joiner's inputs and acks to B blocked), its\nabort blocked; A Phase-4 aborts; B advances; A's abort at `F1 + 4`\nreaches B; no commit evidence. B closes, re-freezes, records the close,\nand its stream to the joiner is empty | **fails**: B keeps the stale\nattempt |\n|\n`npeer_coordinators_higher_abort_with_commit_evidence_keeps_the_slot_live`\n| same, with commit evidence, and the abort names another slot |\n**fails** |\n| `a_coordinators_higher_abort_drops_its_pre_reopen_pending_attempt` |\npre-reopen pending at 10; aborts from another peer, at 10 for another\nslot, and at 9 leave it; A's abort at 12 drops it with no restore\n(status, `disconnect_frame`, reserved slots unchanged) and no stale\nwarning; A's directive at 10 is then refused. A's abort at 12 for\nanother slot drops it too and records the closed attempt | **fails** |\n| `npeer_only_the_coordinators_higher_abort_closes_a_reopened_attempt` |\na lower abort from A, or a higher one from another peer, leaves a\nreopened attempt pending | passes (pins the conditions) |\n\nThe reopened tests share a new helper, `reopen_b_for_a_first_attempt`,\nwhich follows the setup of the existing implied-close tests.\n\nHand mutants, each caught:\n- `>` to `>=`, no frame check, no sender check, and a same-slot-only\ncheck;\n- always \"aborted\", always \"committed\", and `pending_reopened || true`;\n- not dropping a pre-reopen attempt, dropping it through the full\nrestore, not recording it, and no `return` after the close;\n- no stream discard on the implied abort.\n\n## Review\n\nA fresh-context review found no Critical or Major issues. It confirmed\nthe inference: the announcer is the only `JoinAborted` sender, opening a\nserve clears it, and R3 is one floor across slots. The bot's Major is\nthe reviewer's Minor 2. Round 1 addresses:\n- **Minor 2 / bot Major:** a cross-slot higher abort dropped a\npre-reopen attempt without covering its stale directive. It is now\nrecorded as closed.\n- **Minor 1:** the implied abort kept the unacked stream to the joiner.\nIt is now discarded, as on the lifecycle abort.\n- **Minor 3 and the nits:** the surviving mutants (a same-slot-only\ncheck, `pending_reopened || true`, a full restore on a pre-reopen drop,\na missing `return`) are now caught. The doc comment of the changed test\nmatches what it tests.\n\n## Validation\n\n- Tier on 59027743 (after `cargo clean -p fortress-rollback`):\n  - fmt and clippy;\n  - full suite 4120, hot-join suite 4121;\n- all-targets listing, API census (2983 symbols), model impact (none\nmapped), and the violation baseline (331).\n- Tier again on f8c55151 (round 1): fmt, clippy, full suite 4120,\nhot-join suite 4121, preflight, all-targets listing, model impact (none\nmapped).\n- Preflight `--full` on faf5cf75 passes after the CHANGELOG entry was\nshortened to the 280-character budget (the only change in the amend).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-18T03:37:28Z",
          "tree_id": "9e604425bae7aa53c3fd8885ac6cd0c57e11eead",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f6e0d99a5114c3ac67a4c69653948700230c1ba7"
        },
        "date": 1797566003111,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 101,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 130,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 189,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 232,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 384,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 207,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 273,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 270,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 357,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 508,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 234,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 327,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 481,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 587,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 99,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 405,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 638,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 885,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 589,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 584,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32006,
            "range": "± 70",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 147426,
            "range": "± 764",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26557,
            "range": "± 208",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24366,
            "range": "± 200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 138912,
            "range": "± 1034",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 129642,
            "range": "± 1115",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50420,
            "range": "± 192",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 377036,
            "range": "± 2014",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241036,
            "range": "± 2583",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1658264,
            "range": "± 64605",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "6ff39976cba09e0ae900066d2de2d802c535e55a",
          "message": "chore(deps): update pymdown-extensions requirement from ~=13.1.2 to ~=14.0.0 in the python-docs group (#1115)\n\nUpdates the requirements on\n[pymdown-extensions](https://github.com/facelessuser/pymdown-extensions)\nto permit the latest version.\nUpdates `pymdown-extensions` to 14.0\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/facelessuser/pymdown-extensions/releases\">pymdown-extensions's\nreleases</a>.</em></p>\n<blockquote>\n<h2>14.0</h2>\n<ul>\n<li><strong>BREAK</strong>: BetterEm, Caret, Tilde, Mark: When\nCommonMark punctuation rules are enabled, escaped punctuation is now\ntreated as punctuation, as it is in CommonMark (e.g.\n<code>**a\\-**b</code> is no longer bold). Escaping punctuation is no\nlonger a way around the rules; disable <code>punctuation</code>\ninstead.</li>\n<li><strong>NEW</strong>: Caret, Tilde: <code>punctuation</code> now\ndefaults to <code>None</code>, which enables CommonMark punctuation\nrules only when\nsuperscript or subscript is disabled, just as before. An explicit\n<code>True</code> or <code>False</code> is now always respected.\nPreviously, <code>False</code> was ignored when superscript or subscript\nwas disabled.</li>\n<li><strong>NEW</strong>: Mark: Add a <code>punctuation</code> option to\nallow disabling CommonMark punctuation rules.</li>\n<li><strong>NEW</strong>: Snippets: Add the <code>url_max_time</code>\noption to limit the total time spent on a single URL, including retries.\nThe default is 60 seconds.</li>\n<li><strong>NEW</strong>: Require at least Python Markdown 3.11.0 for\nperformance improvements.</li>\n<li><strong>NEW</strong>: The <code>extra</code> install option now\nrequires at least Pygments 2.20.</li>\n<li><strong>NEW</strong>: Highlight: Require at least Pygments 2.20 when\nPygments is enabled. If using an older version, an error\nwill be raised.</li>\n<li><strong>FIX</strong>: Critic: Reject an invalid <code>mode</code>\ninstead of silently treating it as <code>reject</code>.</li>\n<li><strong>FIX</strong>: ProgressBar: Reject non-positive\n<code>progress_increment</code> values when <code>level_class</code> is\nenabled.</li>\n<li><strong>FIX</strong>: SuperFences, Highlight, Arithmatex: Preserve\ndouble quotes in HTML attribute values, including custom\nfences, without double-encoding existing character references.</li>\n<li><strong>FIX</strong>: Highlight: Fix character references (e.g.\n<code>&amp;quot;</code>) in <code>css_class</code> and in the IDs of\nline spans and line\nanchors being escaped twice with Pygments 2.20+.</li>\n<li><strong>FIX</strong>: Blocks: Fix a block that follows another block\nwith no blank line between them, in a list nested in a\nblock, being moved out of the list.</li>\n<li><strong>FIX</strong>: FancyLists: Numbered lists should only accept\nASCII digits.</li>\n<li><strong>FIX</strong>: PathConverter, B64: Fix Windows\n<code>file://</code> URLs that use backslashes raising a\n<code>ValueError</code> on\nPython 3.16.</li>\n<li><strong>FIX</strong>: PathConverter: Escape converted URLs so that\nquotes in a query or fragment cannot break out of the\nattribute and literal character references (e.g.\n<code>&amp;amp;copy;</code>) are preserved.</li>\n<li><strong>FIX</strong>: PathConverter: Keep an empty query or fragment\n(e.g. <code>page.html#</code>) when converting URLs.</li>\n<li><strong>FIX</strong>: PathConverter: Do not convert links that start\nwith <code>//</code> when a slash is written as a character\nreference.</li>\n<li><strong>FIX</strong>: PathConverter, B64: Fix an unescaped\n<code>&amp;</code> in a raw HTML URL being read as a character reference\nwhen it is\nfollowed by a name that only starts like one (e.g.\n<code>?a=1&amp;region=us</code> became <code>?a=1®ion=us</code>).</li>\n<li><strong>FIX</strong>: MagicLink: The <code>mention</code> label is\nnow used in the title of shortened user links.</li>\n<li><strong>FIX</strong>: StripHTML: Read attributes the way browsers\ndo, so attributes are no longer missed when they are separated\nby <code>/</code> (<code>&lt;img/onerror=...&gt;</code>) or by nothing\nafter a quoted value, or when the tag contains a name or unquoted value\nwith characters such as <code>@</code>, <code>.</code>, or\n<code>&quot;</code>. Text inside the value of another attribute is no\nlonger stripped, and\n<code>on*</code> attributes and attributes listed in\n<code>strip_attributes</code> are now also stripped when they have no\nvalue\n(<code>&lt;details open&gt;</code>).</li>\n<li><strong>FIX</strong>: StripHTML: End tags are read with their\nattributes, as browsers do, so a quoted value in an end tag no\nlonger hides the tags that follow it, and an end tag with attributes or\na slash (<code>&lt;/script x&gt;</code>) now ends the content\nof <code>script</code> and <code>style</code>.</li>\n<li><strong>FIX</strong>: StripHTML: Improve scanning time caused by\nlong runs of white space in a tag.</li>\n<li><strong>FIX</strong>: StripHTML: Fix a <code>KeyError</code> when a\ntag name only matches <code>script</code> or <code>style</code> through\nUnicode case folding\n(e.g. <code>&lt;ſcript&gt;</code>).</li>\n<li><strong>FIX</strong>: BetterEm, Caret, Tilde, Mark: Pair delimiters\nin the same order as the CommonMark reference\nimplementation. This fixes a number of cases that did not follow\nCommonMark, including the &quot;rule of 3&quot; when\nthe closer can also open, text after several spans that close at once\nending up in the wrong span, and\npairing resuming in the middle of a delimiter run that could not be\nused.</li>\n<li><strong>FIX</strong>: BetterEm, Caret, Tilde, Mark: Inline elements\n(code, HTML, links, etc.) next to a delimiter count as\npunctuation, as their source would in CommonMark, and hard line breaks\ncount as white space.</li>\n</ul>\n<!-- raw HTML omitted -->\n</blockquote>\n<p>... (truncated)</p>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/2c4865650bb91b9c75287ac4d102b1e7761614f4\"><code>2c48656</code></a>\nFormatting fixes</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/162adf66d0fe88a735196564707836daf669e0f9\"><code>162adf6</code></a>\nMerge commit from fork</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/0516fb7d8e9aa603ff16e4a6448e01c54d53b094\"><code>0516fb7</code></a>\nMerge commit from fork</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/18e7b8221512371d639025c69fe99665d1c288b6\"><code>18e7b82</code></a>\nMerge commit from fork</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/eca623256a6a9f4b8ad026934053790d35b4d1c7\"><code>eca6232</code></a>\nReject an invalid Critic mode instead of treating it as reject (<a\nhref=\"https://redirect.github.com/facelessuser/pymdown-extensions/issues/3109\">#3109</a>)</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/22a1ffd5c6799ee06730319d1814be1e94162173\"><code>22a1ffd</code></a>\nTabbed: Fix exception when a tab follows HTML using tab group\nclasses</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/c9d425dbad6feb4f15805d30246f6b1552fa7e1c\"><code>c9d425d</code></a>\nBlocks: Do not add duplicate classes when applying\n<code>attrs</code></li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/1725912b90144f640fd33f1d2ce99a6790f97230\"><code>1725912</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/facelessuser/pymdown-extensions/issues/3108\">#3108</a>:\nKeep consecutive tab blocks together when the group...</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/295ab400eaff93d0913f238172bce7483a7bb0e4\"><code>295ab40</code></a>\nFix other documented API inaccuracies</li>\n<li><a\nhref=\"https://github.com/facelessuser/pymdown-extensions/commit/5f9ab8d0f3ce7d8a5bc4edadb1969fea182324e8\"><code>5f9ab8d</code></a>\nFix the Blocks string validator examples and signatures (<a\nhref=\"https://redirect.github.com/facelessuser/pymdown-extensions/issues/3107\">#3107</a>)</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/facelessuser/pymdown-extensions/compare/13.1.2...14.0\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-18T03:56:34Z",
          "tree_id": "cac23e1535a5b9d59d4069a7af35a1a73a68a2dc",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6ff39976cba09e0ae900066d2de2d802c535e55a"
        },
        "date": 1797567027418,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 108,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 197,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 281,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 249,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 350,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 526,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 141,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 184,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 273,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 328,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 387,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 474,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 564,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 329,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 435,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 608,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 776,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 451,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 758,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1044,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 804,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 806,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 363,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42891,
            "range": "± 556",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190276,
            "range": "± 848",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35219,
            "range": "± 1027",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32301,
            "range": "± 565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 177592,
            "range": "± 2401",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 168246,
            "range": "± 1810",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 69053,
            "range": "± 7112",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 457661,
            "range": "± 4093",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 321042,
            "range": "± 1050",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1998478,
            "range": "± 75655",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "79c6e09841d94508cf0e1ba956efd73b9d72ff18",
          "message": "chore(ci): bump the github-actions-all group with 3 updates (#1118)\n\nBumps the github-actions-all group with 3 updates:\n[Ambiguous-Interactive/review-tools/.github/workflows/agent-metrics.yml](https://github.com/ambiguous-interactive/review-tools),\n[taiki-e/install-action](https://github.com/taiki-e/install-action) and\n[Ambiguous-Interactive/review-tools/.github/workflows/dispatch-coordinated-review.yml](https://github.com/ambiguous-interactive/review-tools).\n\nUpdates\n`Ambiguous-Interactive/review-tools/.github/workflows/agent-metrics.yml`\nfrom 1.1.2 to 1.1.4\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/Ambiguous-Interactive/review-tools/commit/cb3cba76bff7f523329efe92d06809bf6de050f9\"><code>cb3cba7</code></a>\nKeep dispatch transport failures advisory (<a\nhref=\"https://redirect.github.com/ambiguous-interactive/review-tools/issues/12\">#12</a>)</li>\n<li><a\nhref=\"https://github.com/Ambiguous-Interactive/review-tools/commit/a9b91797c5b384f6f257c19d805075500b60f3e9\"><code>a9b9179</code></a>\nAdd the shared-budget review dispatcher (<a\nhref=\"https://redirect.github.com/ambiguous-interactive/review-tools/issues/11\">#11</a>)</li>\n<li>See full diff in <a\nhref=\"https://github.com/ambiguous-interactive/review-tools/compare/5aabfe60ec294f8160b70d0a712c561db5e3fa29...cb3cba76bff7f523329efe92d06809bf6de050f9\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `taiki-e/install-action` from 2.90.18 to 2.91.1\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/taiki-e/install-action/releases\">taiki-e/install-action's\nreleases</a>.</em></p>\n<blockquote>\n<h2>2.91.1</h2>\n<ul>\n<li>\n<p>Update <code>uv@latest</code> to 0.13.14.</p>\n</li>\n<li>\n<p>Update <code>mdbook-d2@latest</code> to 0.3.11.</p>\n</li>\n</ul>\n<h2>2.91.0</h2>\n<ul>\n<li>\n<p>Fix an issue where the <code>oxfmt</code> version was referenced with\nthe <code>oxlint</code> version instead of the <code>oxfmt</code>\nversion. (<a\nhref=\"https://redirect.github.com/taiki-e/install-action/pull/2081\">#2081</a>,\nthanks <a\nhref=\"https://github.com/rami3l\"><code>@​rami3l</code></a>)</p>\n</li>\n<li>\n<p>Update <code>oxfmt@latest</code> to 0.82.0.</p>\n</li>\n<li>\n<p>Update <code>tombi@latest</code> to 1.12.0.</p>\n</li>\n<li>\n<p>Update <code>rclone@latest</code> to 1.76.1.</p>\n</li>\n<li>\n<p>Update <code>protoc@latest</code> to 3.37.0.</p>\n</li>\n<li>\n<p>Update <code>d2@latest</code> to 0.11.0.</p>\n</li>\n<li>\n<p>Update <code>cargo-hack@latest</code> to 0.6.48.</p>\n</li>\n</ul>\n<h2>2.90.19</h2>\n<ul>\n<li>\n<p>Work around <a\nhref=\"https://redirect.github.com/actions/runner-images/issues/15504\">GitHub\nActions runner issue that <code>unzip</code> command sometimes\nunavailable</a> by using <code>7z</code>. (<a\nhref=\"https://redirect.github.com/taiki-e/install-action/pull/2080\">#2080</a>)</p>\n</li>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.6.</p>\n</li>\n</ul>\n</blockquote>\n</details>\n<details>\n<summary>Changelog</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/taiki-e/install-action/blob/main/CHANGELOG.md\">taiki-e/install-action's\nchangelog</a>.</em></p>\n<blockquote>\n<h1>Changelog</h1>\n<p>All notable changes to this project will be documented in this\nfile.</p>\n<p>This project adheres to <a href=\"https://semver.org\">Semantic\nVersioning</a>.</p>\n<!-- raw HTML omitted -->\n<h2>[Unreleased]</h2>\n<h2>[2.91.3] - 2026-12-16</h2>\n<ul>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.9.</p>\n</li>\n<li>\n<p>Update <code>vacuum@latest</code> to 0.43.2.</p>\n</li>\n<li>\n<p>Update <code>protoc-gen-connect-openapi@latest</code> to 0.31.0.</p>\n</li>\n<li>\n<p>Update <code>cargo-nextest@latest</code> to 0.9.154.</p>\n</li>\n</ul>\n<h2>[2.91.2] - 2026-12-15</h2>\n<ul>\n<li>\n<p>Update <code>oxfmt@latest</code> to 0.83.0.</p>\n</li>\n<li>\n<p>Update <code>yq@latest</code> to 4.55.1.</p>\n</li>\n<li>\n<p>Update <code>uv@latest</code> to 0.13.15.</p>\n</li>\n<li>\n<p>Update <code>ubi@latest</code> to 0.14.0.</p>\n</li>\n<li>\n<p>Update <code>mise@latest</code> to 2026.12.8.</p>\n</li>\n<li>\n<p>Update <code>dprint@latest</code> to 0.67.1.</p>\n</li>\n<li>\n<p>Update <code>cargo-zigbuild@latest</code> to 0.25.0.</p>\n</li>\n<li>\n<p>Update <code>cargo-xwin@latest</code> to 0.25.0.</p>\n</li>\n<li>\n<p>Update <code>cargo-vet@latest</code> to 0.10.5.</p>\n</li>\n<li>\n<p>Update <code>cargo-binstall@latest</code> to 1.30.0.</p>\n</li>\n<li>\n<p>Update <code>biome@latest</code> to 2.6.11.</p>\n</li>\n</ul>\n<h2>[2.91.1] - 2026-12-12</h2>\n<ul>\n<li>Update <code>uv@latest</code> to 0.13.14.</li>\n</ul>\n<!-- raw HTML omitted -->\n</blockquote>\n<p>... (truncated)</p>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/062d82859d20a0f57c83c675991076a8024f2d02\"><code>062d828</code></a>\nRelease 2.91.1</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/0606ed6fbda656ce1ff3fe8d96e9f5bfa6973a7b\"><code>0606ed6</code></a>\nUpdate mise manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/066f068bdd36250bbe9e38213ae68443aa71bdc2\"><code>066f068</code></a>\nUpdate <code>uv@latest</code> to 0.13.14</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/8fa7a8578628fcf67caa3c3dd5ecbdd7662672ed\"><code>8fa7a85</code></a>\nUpdate <code>mdbook-d2@latest</code> to 0.3.11</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/2043f08db94444fab578425570c356c4765df8da\"><code>2043f08</code></a>\nUpdate cargo-vet manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/6b1983e84476c97f6b18dcdbcd440e2c7b9cb579\"><code>6b1983e</code></a>\nRelease 2.91.0</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/cb6b54ad9db09ae337424ff21b63f140cfe33b00\"><code>cb6b54a</code></a>\nUpdate changelog</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/fc2700f75a9005c0e30e2195a158e5341bc9ff5e\"><code>fc2700f</code></a>\nFix release detection for <code>oxfmt</code> (<a\nhref=\"https://redirect.github.com/taiki-e/install-action/issues/2081\">#2081</a>)</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/13b45758d72ad3d1b853ee13e613a7457a108a0b\"><code>13b4575</code></a>\nUpdate uv manifest</li>\n<li><a\nhref=\"https://github.com/taiki-e/install-action/commit/b4aef5d2b6f8148840fd10544fe51c804d8d2084\"><code>b4aef5d</code></a>\nUpdate <code>tombi@latest</code> to 1.12.0</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/taiki-e/install-action/compare/ddbdb3c12fbe943b2930a6348dda5ca57d70454f...062d82859d20a0f57c83c675991076a8024f2d02\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates\n`Ambiguous-Interactive/review-tools/.github/workflows/dispatch-coordinated-review.yml`\nfrom b67ea0fcb1c571ff16e0d2a7f08b49aa729348c0 to\n1fefbc98d41f1ea68f39e6c6b8a7309e9d69694a\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/Ambiguous-Interactive/review-tools/commit/1fefbc98d41f1ea68f39e6c6b8a7309e9d69694a\"><code>1fefbc9</code></a>\nExpose the reusable dispatch job timeout</li>\n<li>See full diff in <a\nhref=\"https://github.com/ambiguous-interactive/review-tools/compare/b67ea0fcb1c571ff16e0d2a7f08b49aa729348c0...1fefbc98d41f1ea68f39e6c6b8a7309e9d69694a\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-18T04:03:49Z",
          "tree_id": "be63517ba0d8fe50ee64afa998b28fa2d7629e1d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/79c6e09841d94508cf0e1ba956efd73b9d72ff18"
        },
        "date": 1797567510792,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 77,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 217,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 301,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 248,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 344,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 527,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 141,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 184,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 306,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 418,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 473,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 567,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 330,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 436,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 617,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 790,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 154,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 468,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 723,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1021,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 771,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 763,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 366,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42583,
            "range": "± 211",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190852,
            "range": "± 959",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 34984,
            "range": "± 152",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31839,
            "range": "± 166",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 176863,
            "range": "± 2075",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 167645,
            "range": "± 1446",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67976,
            "range": "± 167",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 453422,
            "range": "± 2861",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 312146,
            "range": "± 1918",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1887551,
            "range": "± 74779",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "72e4f3c52466aa97186e6a2e8e946e1920a29d8d",
          "message": "fix(spectator): a host's earlier-cycle report does not lower a later freeze (#1101) (#1117)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1101.\n\n## Problem\n\nA spectator lowers a dropped slot's freeze to the lowest freeze any host\nreports, on two paths:\n- `converge_latched_drop_status` → `converge_frozen_era`, when a report\narrives for a frame in a closed era;\n- `converged_drop_status`, when a frame commits.\n\nNeither checked which drop cycle the report belongs to. A host whose own\nstream had already reported a drop's follow (epoch 2) could then report\na later frame as still in that drop (epoch 1). The later era, or a later\ndrop, was lowered to that freeze, and its live frames played as frozen.\n\nThe disconnect-witness table already treats such a report as an earlier\ncycle's and ignores it: `witness_host_status_reports` compares each\nreport's epoch with that host's high-water.\n\n## Fix\n\nThe fix carries that arrival-time verdict to the staged snapshot:\n- `witness_host_status_reports` returns the slots whose report was below\nthe host's high-water on arrival, as `StaleSlots`. That is a bitset in a\n`SmallVec<[u64; 1]>`. It stays empty, with no allocation, unless a slot\nis stale, and holds 64 slots inline. Growth uses `try_reserve`; a\nfailure is reported as an `InternalError` violation.\n- `HostFrameSnapshot` keeps the set. `snapshot_freeze_frame`, the one\nreader behind both convergence paths, ignores a stale slot.\n- `commit_canonical_snapshot` skips the merge for a slot whose canonical\nreport was stale. That host's stream already moved past it, and the\nlatch holds what the host reported since. Without this, once host 0\nleft, host 1's earlier-cycle report lowered the latch through the\ndisconnected-to-disconnected arm.\n\nWhy it is sound:\n- **Order:** a host's frames reach the session in order. `on_input`\nrefuses a gap and skips frames at or below `last_recv_frame`. Each\nhost's epochs only grow, and per-frame status (#1097) keeps them\nnon-decreasing along the stream. So an honest host's first report for a\nframe is never below its own high-water.\n- **Per host only:** the comparison is never across hosts. As the issue\nwarns, hosts' epochs can differ; an aborted reopen, for example, bumps\nonly the hosts that reopened.\n- **First writer wins:** the snapshot for `(host, frame)` is staged from\nthe first report, so a later re-send of an old frame cannot mark it\nstale.\n\n**Residuals:**\n- A host whose stream never reported the later cycle is not caught, for\nexample when its only report is the stale one. Nothing in its own stream\ncontradicts it.\n- The epoch comparison is a plain `<`, as in the witness table, so it\ndoes not survive a `u16` epoch wrap (65,536 transitions of one slot on\none host). That is pre-existing, and filed as #1119.\n\nThe CHANGELOG folds this into the spectator entry for #1039, #1097 and\n#1103 (275 characters; 24 entries). `PLAN.md` drops #1101. One new\nviolation site takes the baseline to 332.\n\n## Tests (red first)\n\n| Test | Case | On main |\n| --- | --- | --- |\n| `a_hosts_earlier_cycle_report_does_not_lower_a_later_era` | Host 0\nsets up closed eras (2, 5) and (9, 13). Host 1 streams frames 0..=5\n(drop at epoch 1, follow at epoch 2), then reports frame 6 as dropped at\n6. With epoch 1, frames 7..=9 stay `Confirmed`; with epoch 3, the era's\nown cycle, they are lowered to `(46, Disconnected)` | **fails**: frames\n7..=9 play `(46, Disconnected)` at epoch 1 |\n| `a_staged_earlier_cycle_report_is_not_folded_into_a_later_drop` | Host\n1's epoch-1 report is staged at frame 11 before host 0's second drop\ncommits; the latch stays at 9 | **fails**: the latch is lowered to 6 |\n| `a_canonical_hosts_earlier_cycle_report_keeps_the_latch` | host 0\ncommits through its drop at 10 (latch 9), then leaves; host 1, now\ncanonical, commits its epoch-1 report at frame 11. The latch stays at 9\nand frames 7..=9 stay `Confirmed` | **fails**: the latch is lowered to 6\n|\n| `stale_slots_mark_exactly_the_given_slots` | the bitset across word\nboundaries (1, 63, 64, 130), inline for 64 slots | new type |\n\nHand mutants, each caught:\n- not consulting the mask: the dead field does not compile;\n- marking every slot: 14 existing tests fail, so honest reports must\nstay foldable;\n- marking none;\n- bit 0 always, `* 64` for the word, and `<` for `<=` in the growth\ncheck;\n- an inverted mark check (a violation on every mark), now caught by an\nobserver assertion;\n- no canonical skip.\n\n## Review\n\nA fresh-context review found no Critical or Major issues. It confirmed\nno honest host's first report for a frame can be marked stale, short of\nepoch wrap:\n- epochs rise only through `arm_status_epoch`, and a reverted reopen\nbumps;\n- reopen records and status runs keep epochs non-decreasing in frame\norder;\n- `on_input` delivers each frame once, in order;\n- the epoch table and snapshot ring re-index together.\n\nCodeRabbit approved eb4988a1, and the bot found nothing. Round 1\naddresses:\n- **Minor 1:** the canonical path, fixed above. The residual statement\nwas wrong, and is corrected.\n- **Minor 2:** a surviving inverted-mark mutant, now caught.\n- **Minor 3:** epoch wrap, filed as #1119.\n- **Nits:** the field doc, and unused derives.\n\n## Validation\n\n- Tier on eb4988a1 (after `cargo clean -p fortress-rollback`): fmt,\nclippy (with and without `hot-join`, all targets), full suite 4123,\nhot-join suite 4124, preflight `--full` (including the allocation hook\nand the CHANGELOG budget), all-targets listing, API census (2983\nsymbols), model impact (none mapped), and the violation baseline (332).\n- Tier again on 288e8a32 (round 1): fmt, clippy, full suite 4124,\nhot-join suite 4125, preflight, all-targets listing, model impact (none\nmapped), and the violation baseline (332).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-18T04:19:22Z",
          "tree_id": "52f9ecbf2f41d4b8b7a089aa4709330ba2d20342",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/72e4f3c52466aa97186e6a2e8e946e1920a29d8d"
        },
        "date": 1797568406633,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 34,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 97,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 128,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 189,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 230,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 369,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 100,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 139,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 191,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 257,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 361,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 494,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 230,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 319,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 456,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 592,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 397,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 619,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 871,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 595,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 593,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32110,
            "range": "± 225",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 149229,
            "range": "± 1368",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26377,
            "range": "± 141",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24423,
            "range": "± 103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137903,
            "range": "± 438",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 128528,
            "range": "± 4681",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50326,
            "range": "± 219",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 383308,
            "range": "± 1597",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 238538,
            "range": "± 837",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1604729,
            "range": "± 63871",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "df78f5e11a0b59c312836df643cff32550e48260",
          "message": "fix(spectator): order connection-status epochs across the u16 wrap (#1119) (#1120)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1119. It also takes the bot's review follow-up from #1117: a\nstale slot that cannot be recorded now fails closed, by dropping the\nhost.\n\n## Problem\n\nA host arms a slot's `ConnectionStatus::epoch` with `wrapping_add` on\nevery connected/disconnected transition. The spectator ordered epochs as\nplain integers in five places, all in `convergence.rs`:\n- the per-host high-water, and since #1117 the stale mask that keeps a\nreport's freeze out of convergence;\n- the drop-witness reset;\n- the reactivation provenance check;\n- the adopted-drop witness.\n\nAfter 65,536 transitions of one slot on one host, the epoch wraps to 0:\n- the follow of a drop at 65535 fails provenance (`0 >= 65535`);\n- every later report from that host looks stale;\n- so the spectator stops tracking the slot.\n\nThe mesh side compares epochs only for equality, so this is\nspectator-only.\n\n## Fix\n\n- **`epoch_newer(a, b)`:** serial-number order (RFC 1982). `a` is newer\niff the forward distance from `b` is in `1..0x8000`. One host's epochs\nstay within a short window of each other, so the order is unambiguous.\nAll five sites use it.\n- **`epoch_at_or_after(a, b)`:** `a == b || epoch_newer(a, b)`. The two\ngates that need a report at or past an epoch use it: the provenance gate\nand the stale check. At exactly `0x8000` apart neither epoch is newer,\nso these gates fail closed there: the report is stale and unwitnessed.\nThat case is unreachable in practice.\n- **`host_status_epoch` becomes `Option<u16>`:** before a host's first\nreport there is nothing to compare with. Without this, a first epoch at\nor above `0x8000`, such as the one a hot-joined host carries from its\nsnapshot, would look older than an initial 0 and be marked stale.\n- **The high-water never moves back:** a stale report no longer touches\nit. Before, `max` did the same job.\n- **Fail closed (from #1117's review):** if a stale slot cannot be\nrecorded, which needs more than 64 slots and an allocation failure,\n`witness_host_status_reports` returns `None`. It marks every stale slot\nin a read-only first pass, so it has changed nothing by then.\n- **Drop the host rather than stall:** the input was already acked and\nwill not be re-sent, so a report the spectator cannot stage leaves its\nframe incomplete for good. `handle_host_input` now returns `false` in\nthat case, and the caller drops the host with a `Disconnected` event, as\nit does for an input without a snapshot. The same applies when the frame\nsnapshot itself cannot be allocated: before, that was a silent return\nthat stalled the stream; it now reports an Error violation and drops the\nhost.\n\nThe CHANGELOG folds this into the spectator entry: 274 characters, 24\nentries. The violation baseline is now 333: one message changed, and the\nsnapshot allocation failure is a new Error site.\n\n## Tests (red first)\n\n| Test | Case | On main |\n| --- | --- | --- |\n| `a_follow_across_the_epoch_wrap_is_followed` | a drop at epoch 65535,\nthen a follow at epoch 0 | **fails**: the follow is refused, and the\nslot stays frozen |\n| `a_lower_freeze_after_the_epoch_wrap_is_folded` | two hosts across the\nwrap; host 1's lower freeze (7) of the drop at epoch 1 | **fails**: host\n1's report looks stale, and the latch stays at 9 |\n| `a_hosts_first_report_is_never_stale` | a host whose first report\ncarries epoch 40,001 lowers the freeze | passes; it pins the `Option`\nhigh-water against a naive serial change |\n| `the_drop_witness_and_high_water_order_epochs_across_the_wrap` | the\nwitness resets from 65535 to 1; two later reports at 65535 are both\nstale; the high-water stays 1 | |\n| `epoch_order_is_serial` | boundaries of both orders: equal, ±1, the\nwrap, `0x7fff`, `0x8000`, `0x8001` | |\n| `a_report_half_the_epoch_space_away_is_refused` | provenance and\nstaleness at `0x8000` from the witness or high-water | |\n| `a_first_report_past_half_the_epoch_space_is_not_stale` | the\nunit-level form of the first-report check | |\n| `adopting_a_drop_after_the_wrap_resets_the_witness` | the adopted-drop\nsite, across the wrap | |\n\nEnd to end, `a_lower_freeze_after_the_epoch_wrap_is_folded` needs the\nfollow at epoch 0 first, so on main it fails there.\n`the_drop_witness_and_high_water_order_epochs_across_the_wrap` pins the\nepoch-1 report's staleness on its own.\n\nHand mutants, each caught:\n- `<= 0x8000`, and no zero check;\n- a high-water that moves back on a stale report, and one that starts at\n`Some(0)`;\n- strict provenance, and the half-range form of provenance and\nstaleness;\n- plain `>` for the witness reset and the adopted drop, and plain `<`\nfor staleness;\n- a second pass that ignores the stale mask;\n- `epoch_at_or_after` without equality.\n\nThe drop-the-host paths need an allocation failure to reach, so no test\ncovers them.\n\n## Model (`SpectatorReactivationEpoch.tla`)\n\nThe spec compared generations as integers, so it could not see the wrap.\n- **Statuses** still carry the generation, for the ground-truth\ninvariants.\n- **Every spectator-side epoch comparison** goes through `EpochNewer`.\nIt compares wire epochs `Wire(g) = (EPOCH_BASE + g) % EPOCH_MOD` in\nserial order, as `epoch_newer` does.\n- **The high-water** no longer moves back on a stale report.\n- **The stale check and the provenance gate** use `EpochAtOrAfter`, as\nproduction does.\n\nAll configs run at `EPOCH_MOD = 8` and `EPOCH_BASE = 6`, so generations\n0..3 travel as wire epochs 6, 7, 0, 1. That puts every gate across the\nwrap.\n\n| Config | Result |\n| --- | --- |\n| `Epoch` (default, CI) | PASS, 10,890 distinct states |\n| `EpochProvOnly` | PASS, 10,946 distinct states |\n| `EpochBlind` | `NoFalseResurrection` violated, as before |\n| **`EpochWrapBlind`** (new; pre-#1119 plain order, both gates on) |\n`GateAcceptsBoundaryWitness` violated: a genuine rejoin after the wrap\nis frozen out |\n\nI ran TLC locally with the cached `tla2tools.jar`, whose SHA-256 matches\nthe pinned `.tla-tools-digest`. On main, the TLA+ job is red for an\nunrelated reason: the download digest mismatch tracked by #1093.\n\n## Validation\n\n- **Formatting and lints:** `cargo fmt` OK. `clippy` OK, both with\n`--all-targets --features hot-join,tokio,json` and without features.\n- **Tests:**\n  - full suite: 4,132 passed;\n  - hot-join suite: 4,133 passed;\n  - spectator tests: 210 passed;\n- `cargo nextest list --locked --all-targets --features\ntokio,json,hot-join,violation-census` OK.\n- **Preflight:** `preflight --full` OK.\n- **Checks:**\n  - public API census matches (2,983 symbols);\n  - violation baseline: 333, matching;\n  - changelog release-ready: OK;\n  - TLA config consistency: OK, and its tests pass (39);\n  - model impact: verification update present.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-18T04:59:23Z",
          "tree_id": "829be1303cfdd102ea4c78f285167dba288fdf6e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/df78f5e11a0b59c312836df643cff32550e48260"
        },
        "date": 1797570752250,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 73,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 101,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 88,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 130,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 203,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 237,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 385,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 82,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 129,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 144,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 204,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 272,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 355,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 491,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 239,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 317,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 460,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 594,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 389,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 609,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 894,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 594,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 595,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32136,
            "range": "± 199",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 147596,
            "range": "± 728",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26652,
            "range": "± 224",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24259,
            "range": "± 66",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137883,
            "range": "± 744",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 128381,
            "range": "± 752",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50673,
            "range": "± 143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371936,
            "range": "± 1864",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 240615,
            "range": "± 894",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1608290,
            "range": "± 67015",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "555a3be285e26aeb05a2ffc68a3523f27ad15a4a",
          "message": "fix(spectator): report a dropped host once and stop it holding back commits (#1121) (#1122)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1121, a follow-up to #1120's review.\n\n## Problem\n\nPR #1120 made the spectator drop a host whose acked input it cannot\nstage, as it already did for an input without a connect-status snapshot\n(#899). Both paths enqueued their own `Disconnected` event and returned\nthe host for removal at the end of the poll. That left two gaps, both\nreachable only when an allocation fails (or, for the missing-snapshot\narm, never from a builder-made host):\n\n1. **Duplicate `Disconnected` events.** The poll loop collapses repeated\n`Disconnected` and `Goodbye` events. It still processes later inputs,\nsince a final input can follow a `Goodbye`. Each failing input enqueued\nanother `Disconnected`, so `[Input(fail), Input(fail)]` or `[Goodbye,\nInput(fail)]` reported the host twice.\n2. **Held-back commits.** `disconnecting_hosts` is computed before the\nloop, so a host dropped mid-batch stayed canonical for the rest of the\npoll. Its snapshot for the failed frame can never complete, so commits\nwaited on it. A host leaving in the same poll, with a `Goodbye` and its\nfinal inputs, never committed its final frame before both hosts were\nremoved.\n\n## Fix\n\n- **Report once:** the loop now enqueues `Disconnected` when it first\nsees a host leave, whether it disconnected, said goodbye or was dropped\nfor an input. `handle_event` only returns the host.\n- **Stop being canonical:** `drop_host_for_input` marks a dropped host\nas disconnecting at once. It serves both drop paths. Its push stays\nwithin the capacity `poll` reserves for every host.\n- **Any host order:** batches run in host order, so a leaving host's\nbatch can run while a host dropped later in the poll is still canonical.\nWith no host surviving the poll, `process_host_event_batches` now\ncommits what each leaving host staged before removing them. When a host\nsurvives, nothing changes: the survivor stays canonical.\n- **`StaleSlots::mark` reserves exactly** (a mutation-lane follow-up to\n#1117). The lane missed two mutants of the reserve amount (`word + 1 -\nlen`). The `resize` that followed grew the vector to the right length\nwhatever was reserved, so a short reserve would have fallen through to\nan infallible allocation: the abort the reserve exists to prevent.\n`mark` now reserves `missing` words and extends by exactly `missing`, so\nthe amount decides the length, which the test pins after each growth.\n- **Testable seam:** the poll's batch handling moves into\n`process_host_event_batches`, with no change in behaviour, so tests can\ndrive it directly.\n- **Comment fix:** in `witness_host_status_reports`, the \"neither newer\nnor the same\" arm is reachable when the witness lags by half the epoch\nspace or more. It keeps the older witness, which is the safe direction.\n\nNo CHANGELOG entry: this changes allocation-failure paths only, and\nrefines #1120's unreleased drop path.\n\n## Tests (red first)\n\n| Test | On main |\n| --- | --- |\n| `a_host_dropped_for_its_input_is_reported_disconnected_once`: host 0\nsends `[Input(fail), Input(fail)]` and host 1 sends `[Goodbye,\nInput(fail)]` | **fails**: `[7161, 7161, 7162, 7162]` instead of `[7161,\n7162]` |\n|\n`a_host_dropped_for_its_input_does_not_hold_back_a_leaving_hosts_final_frame`:\nhost 0 sends `[Input(fail)]` and host 1 sends `[Goodbye, Input(0, 11),\nInput(0, 22)]` | **fails**: frame 0 is not committed (`Frame(-1)`) |\n|\n`a_host_dropped_after_a_leaving_hosts_final_frame_does_not_hold_it_back`:\nthe same batches with the hosts swapped | **fails**: frame 0 is not\ncommitted |\n| `stale_slots_mark_exactly_the_given_slots` (extended) pins the length\nafter each growth | catches both missed reserve mutants |\n\n`spectator_drops_a_host_whose_input_carries_no_status_snapshot` (#899)\nnow goes through the batch path, since `handle_event` no longer enqueues\nthe event itself.\n\nHand mutants, each caught:\n- no flush, or a flush only when a host survives;\n- the lane's two `StaleSlots` reserve mutants;\n- no dedupe;\n- a helper that does not mark the host;\n- a missing-snapshot arm that skips the helper;\n- a `Goodbye` that is not returned.\n\nThe unstageable-input call site (`!handle_host_input(..)`) needs an\nallocation failure to reach. The tests use the missing-snapshot input,\nwhich goes through the same helper. #1121 item 3, a test-only allocation\nrefusal to reach that call site, is split out to #1123.\n\n## Validation\n\n- **Formatting and lints:** `cargo fmt` OK. `clippy` OK, both with\n`--all-targets --features hot-join,tokio,json` and without features.\n- **Tests:**\n  - full suite: 4,135 passed;\n  - hot-join suite: 4,136 passed;\n  - spectator tests: 213 passed;\n- `cargo nextest list --locked --all-targets --features\ntokio,json,hot-join,violation-census` OK.\n- **Preflight:** `preflight --full` OK.\n- **Checks:**\n  - public API census matches (2,983 symbols);\n  - violation baseline: 333, matching;\n  - model impact: no mapped verification impact.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-18T05:32:15Z",
          "tree_id": "8a3b77522e466911151a9a57bf5731f68656baa1",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/555a3be285e26aeb05a2ffc68a3523f27ad15a4a"
        },
        "date": 1797572838218,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 100,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 42,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 60,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 116,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 156,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 216,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 107,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 129,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 179,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 212,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 246,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 314,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 166,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 207,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 287,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 386,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 61,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 85,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 401,
            "range": "± 51",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 663,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 973,
            "range": "± 47",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 416,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 418,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 22922,
            "range": "± 314",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 106486,
            "range": "± 1122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 19022,
            "range": "± 176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 17450,
            "range": "± 142",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 97511,
            "range": "± 1103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 91725,
            "range": "± 351",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 36133,
            "range": "± 108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 327781,
            "range": "± 2850",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 170379,
            "range": "± 695",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1438131,
            "range": "± 37188",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "06a8445bebedf70d06e6f986a3712e03df6ff109",
          "message": "test(spectator): reach the unstageable-input drop with a test-only growth refusal (#1123) (#1124)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\nFixes #1123, the test-coverage item 3 of #1121, which was split out of\n#1122.\n\n## Gap\n\n`handle_event` drops a host when `handle_host_input` returns `false`.\nThat happens only when the spectator cannot stage an acked input: the\nstale mask (`StaleSlots`) cannot grow, or the frame snapshot cannot\nallocate. No test reached that call site. The tests reached the shared\ndrop helper only through the missing-snapshot arm. So a mutant that\nignored `handle_host_input`'s return, or skipped `drop_host_for_input`\non that path, passed every test.\n\n## Change\n\n- **Hook:** `StaleSlots::mark` asks `stale_growth_allowed()` before it\nreserves. Outside unit tests it always allows.\n- **Test refusal:** a unit test refuses growth through a thread-local in\nthe `tests` module and a RAII guard (`RefuseStaleGrowth`). It refuses\nevery growth, even into the inline word that a real allocator cannot\nfail, to reach the path a failed allocation takes past 64 slots.\n- **Guard behaviour:** the guard restores the previous setting on drop.\nIt is `#[must_use]`, and `!Send` because it must drop on the thread\nwhose flag it set.\n- **One function for both builds:** the hook mirrors\n`endpoint_in_relay_gate`, so no compiled-out variant leaves mutants that\nonly the other build could catch.\n- **Clippy:** the hook returns `!refused`, which keeps `let_and_return`\nquiet in the non-test build.\n\n## Test\n\n`a_host_whose_stale_report_cannot_be_recorded_is_dropped`:\n- **Setup:** two hosts commit frame 0 with slot 1 at epoch 6.\n- **Under test:** with growth refused, host 0's frame-1 report carries\nslot 1 at epoch 4, which is stale. In the same poll, host 1 leaves with\na `Goodbye` plus its frame-1 inputs.\n- **Asserts:**\n  - one Error violation: \"could not record host 0's stale status\";\n  - one `Disconnected` per host, and both hosts removed;\n  - frame 1 committed through the leaving host.\n\nMutants, each caught by this test (before it, the first two passed every\ntest):\n- ignoring `handle_host_input`'s return;\n- skipping `drop_host_for_input` on the `false` path;\n- returning `true` on the stale failure;\n- `||` to `&&` in `mark`;\n- the hook body replaced by `true`;\n- the hook body replaced by `false`, which also fails four other tests.\n\nNo CHANGELOG entry: this is test-only behaviour.\n\n## Validation\n\n- **Formatting and lints:** `cargo fmt` OK. `clippy` OK, both with\n`--all-targets --features hot-join,tokio,json` and without features.\n- **Tests:**\n  - full suite: 4,136 passed;\n  - hot-join suite: 4,137 passed;\n  - spectator tests: 214 passed;\n- `cargo nextest list --locked --all-targets --features\ntokio,json,hot-join,violation-census` OK.\n- **Preflight:** `preflight --full` OK.\n- **Checks:**\n  - public API census matches (2,983 symbols);\n  - violation baseline: 333, matching;\n  - model impact: no mapped verification impact.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-18T05:57:11Z",
          "tree_id": "96a041339d969d1828754ef175d1d50ffdd3c4ac",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/06a8445bebedf70d06e6f986a3712e03df6ff109"
        },
        "date": 1797574200327,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 71,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 52,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 113,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 164,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 220,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 62,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 71,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 136,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 148,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 200,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 212,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 255,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 305,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 195,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 207,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 298,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 374,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 61,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 373,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 637,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 952,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 419,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 415,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 209,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 22776,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 105758,
            "range": "± 272",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 18833,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 17329,
            "range": "± 259",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 97314,
            "range": "± 1082",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 92399,
            "range": "± 1633",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 35994,
            "range": "± 60",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 328663,
            "range": "± 5696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 170446,
            "range": "± 739",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1406808,
            "range": "± 50688",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "0f62e1a8f3e61168446de672acaa72d607c55c48",
          "message": "fix(sessions): one failed link removes one of its peers, not both (#1125) (#1126)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1125. When one link fails in both directions and both of its\npeers can still reach everyone else, the mesh now removes one of the two\npeers instead of both.\n\n**The bug.** Each peer of the failed link times out on the other and\nasks to remove it. Both requests reach the surviving peers. A survivor\nkeeps one attempt; the other loses its attempt in one of three ways:\n- a lower operation's prepare supersedes it during inventory;\n- a `Superseded` abort arrives for it during inventory;\n- it was deferred, and the commit that closed the first attempt changed\nthe membership, so it is rebased.\n\nIn all three cases the survivor re-queued the losing target into\n`queued` as its own explicit intent, as if its application had called\n`remove_player`. After the first removal committed, the survivor, now\nthe deterministic coordinator, certified the second removal with the\nremaining survivors. It removed a peer it could still hear, at the\nrequest of a peer that was no longer a member. Every certificate was a\nmajority of its epoch, so no quorum rule caught it.\n\nIn the shapes where the peer removed second had already committed the\nfirst drop, its confirmation was unpinned. It confirmed one more frame\nwith its own live input before the survivors froze its slot below that\nframe. The census row saw a `ConfirmedInputDivergence` at frame 76.\n\n**The fix.** A new guard, `coordinated_drop_requeue_stands`, runs at all\nthree sites. It re-queues a target only while the target is connected\nhere and either:\n- this peer itself asked to remove a handle of the target's endpoint.\n`begin_coordinated_drop_with_origin` records every removal this peer\nstarts in `CoordinatedDropState::local_requests`: the application's\n`remove_player`, its own disconnect verdict (silence timeout, send-queue\noverflow or goodbye), or a queued intent. An attempt names a\nmulti-handle endpoint from its first handle, so a request for any of the\nendpoint's handles counts.\n- this peer has its own evidence against the target: its endpoint has\nstopped (`Disconnected` or `Shutdown`; one still initializing or\nsynchronizing is no evidence), or has latched its silence timeout or\ngoodbye.\n\n**Why liveness is kept.**\n- A genuinely dead target is still removed, because every survivor times\nout on it and queues its own automatic intent.\n- A requester that is still a member keeps its own attempt and resends\nit.\n- The request of a removed peer no longer outlives that peer.\n\n**Bounds and clearing.** `local_requests` is a `BTreeSet<PlayerHandle>`\nbounded by `num_players`. A request that cannot start is forgotten,\nunless an earlier request recorded it. A slot forgets its request when\nit reopens (`reopen_local_connect_status`) or its reactivation commits,\nbecause its new occupant is not the peer the request named. No wire, API\nor allocation-path changes.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Testing\n\n**Red first** (recorded on #1125 before the fix):\n\n- **`one_failed_link_removes_exactly_one_of_its_peers`** (simulation\ncensus): six shapes, N=3/4/5 two-way blocks, under `ContinueWithout`. It\nasserts:\n- exactly one peer of the failed link leaves, and every other peer stays\n`Running`;\n  - every survivor drops exactly that peer, once;\n- only the removed peer may fail an oracle check: the progress bars, or\nits own drop timing out. Nothing else is allowed, so no confirmed\nhistory diverges.\n  - The run replays exactly.\n  - On main it fails at `N=3 0<->2`: two peers leave.\n- **`p2p_four_player_single_failed_link_removes_exactly_one_peer`**\n(session level, `FilterSocket`): four shapes. On main it fails at\n`0<->3`: peers 1 and 2 drop both 0 and 3.\n- The `0<->1` and `1<->3` (N=5) shapes already passed. They stay in as\ncontrols.\n\n**Unit tests:**\n- One for the guard.\n- One for each of the three re-queue sites, each run with no reason, an\nexplicit request, a stopped endpoint and a latched goodbye.\n- One for the request record: automatic and explicit removals are\nrecorded, a request that cannot start is forgotten, and an earlier entry\nsurvives a failed retry.\n- One each for the reopen and reactivation clear.\n- One for a multi-handle endpoint.\n- One for a synchronizing endpoint, which is no evidence until it stops.\n\n**Hand mutants, all killed:**\n- `||` to `&&` in the evidence check;\n- a deleted `!` on `is_running`;\n- the earlier `!is_running()` predicate, which counted a synchronizing\nendpoint as stopped;\n- a flipped connected check;\n- `&&` to `||` in the rollback;\n- `any` to `all` over the endpoint's handles;\n- a removed reopen clear.\n\n**Validation:**\n- `cargo fmt`, clippy (`--all-targets --features hot-join,tokio,json`);\n- nextest full and hot-join;\n- `agent-preflight.py --full`;\n- the violation-site baseline (unchanged, 333);\n- `model-impact.py affected --base origin/main` (no mapped impact);\n- the public API census.\n\n## Docs\n\n- `docs/specs/consensus-posture.md`: a **Removal legitimacy** bullet in\nthe CAP posture.\n- `docs/reconnect-playbook.md`: what a single failed link does.\n- `CHANGELOG.md`: the Unreleased section is at its 24-entry cap, so the\nfix is folded into the related coordinated-drop entry for #1034.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-18T21:56:45Z",
          "tree_id": "5ced243a856f3c5e82536f1c553e27781be6b5b6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/0f62e1a8f3e61168446de672acaa72d607c55c48"
        },
        "date": 1797631894264,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 70,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 182,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 153,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 231,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 371,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 148,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 264,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 273,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 357,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 492,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 234,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 309,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 461,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 582,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 90,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 393,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 605,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 882,
            "range": "± 45",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 596,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 609,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32248,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 148435,
            "range": "± 5008",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26366,
            "range": "± 148",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24320,
            "range": "± 455",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 136585,
            "range": "± 1113",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 128762,
            "range": "± 364",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50883,
            "range": "± 204",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 372708,
            "range": "± 809",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241735,
            "range": "± 3312",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1605227,
            "range": "± 65556",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "dfab09ad11a3fe3c58c835a71a0470069b36c60e",
          "message": "test(simulation): recalibrate the nightly H-BLOAT probe for v5 and ack coalescing (#1131) (#1134)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1131. `CI - Simulation Tests (Nightly)` has been red on `main`\nevery night since 2026-12-14. The ignored, nightly-only targeted probe\n`h_bloat_scale_fragmentation_interaction_is_bounded_and_recovers` fails.\n`merge_nightly_sometimes_state_census` then finds 3 of 4 targeted\nartifacts. No PR lane runs the probe, so neither drift below was caught\nat merge.\n\nTwo merged changes moved it. Each is attributed by running the probe at\nthe commit and at its parent (table on #1131):\n\n1. **#1043 (afc29fc2) carries the input ack on the next Input** instead\nof a standalone InputAck. Its parent, 170ab5f4, passes with the\nlast-green summary line; #1043 fails. At 8,750 B/s on `main`, the\nbandwidth-only Ignore control admits all 22,963 of its bytes within the\nrate plus the 8 KiB burst and never queues:\n- the zero-fragment Ignore control stopped queueing (`the zero-fragment\nIgnore control must activate the configured bucket`);\n- the matched run lost its congestion: 0 tail drops, a 1 KB peak queue,\nand Obey peers 2..15 never wait.\n2. **#1085 (ebda2d2f, protocol v5) adds `Input.blank_reference`, one\nbyte.** The probe at #1085's parent (ebb1309a) gives Ignore [1501, 1501]\nand Obey [1501, 1507]. At #1085 it gives [1502, 1502] and [1502, 1472].\n- Peer 1's last Obey Input below the boundary goes from 1,471 to 1,472\nbytes.\n- `queue_message` alarms at `>=` 1,472, so the alarm fires one Input\nearlier.\n\n## Change (test only)\n\n- The constrained-link rate goes from 8,750 to **7,925 B/s**. Burst\n(8,192) and queue (32,768) are unchanged.\n- The alarm bytes are re-pinned, with a comment naming the commit that\nmoved each value.\n- No assertion is removed or loosened. The lower rate makes the link\nmore constrained.\n\n**How 7,925 was chosen.** A temporary sweep test (not committed) set the\nbandwidth policy on the four bandwidth runs and checked approximations\nof the probe's bandwidth-dependent assertions. Only 7,925 has been\nthrough the real test. Results with burst and queue fixed:\n\n| Rate (B/s) | Result |\n| --- | --- |\n| 5,000–7,750 | fails: Obey queues in the zero-fragment control, alarms\nmultiply, findings lost |\n| 7,800 | fails: admitted reduction < 5%, amplification |\n| **7,825** | pass |\n| 7,850–7,875 | fails: admitted-byte reduction < 5% |\n| **7,900–7,950** | pass |\n| 7,975–8,025 | fails: no sampled Obey drain step |\n| 8,050–8,750 | fails: the zero-fragment control no longer queues |\n\nChanging only the burst at 8,750 (2,048 to 7,168) never passed. 7,925 is\nthe middle of the contiguous band. It also has the widest margin on the\ntightest finding: an 8.1% admitted-byte cut against the 5% bar.\n\nIts summary line closely matches the last green nightly (49065501349,\nbefore #1043):\n\n| `H-BLOAT-SCALE` | last green (8,750, v4) | this PR (7,925, v5) |\n| --- | --- | --- |\n| admitted bytes, Ignore→Obey | 66,360→60,931 | 64,108→58,907 |\n| tail-dropped bytes | 110,030→15,089 | 97,190→4,236 |\n| max queue bytes | 32,764→32,380 | 32,758→32,045 |\n| max queue delay | 1,227→664 ms | 1,173→579 ms |\n| drain step | 412→412 | 412→412 |\n| zero-fragment / Obey skips | [3,3,0…] / [6,6,3…] | [3,3,0…] / [6,6,3…]\n|\n| work / resimulation | 22,472→36,974 / 11,352→25,908 | 22,366→36,891 /\n11,246→25,825 |\n\n## Type of Change\n\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main`: \"No mapped verification\nimpact\").\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (test-only change)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (the probe is red on `main` and green here)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (also with no features)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (N/A)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(N/A: test only)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Red, on `main` (cd430ede), using the nightly command:**\n\n`cargo nextest run --profile ci-simulation-nightly --release\n--run-ignored ignored-only -E\n'test(simulation::census::h_bloat_scale_fragmentation_interaction_is_bounded_and_recovers)'\n--test simulation --features hot-join`\n\nIt fails with `unconstrained Ignore emitted an unexpected oracle\nfailure: … encoded_bytes=1502`, the same failure as the nightly.\n\n**Green:** the same command passes in 4.4 s.\n\n**Full nightly lane, run locally:**\n\n- every probe and shard in the fleet `-E` filter, with\n`FORTRESS_SIM_TIER=nightly` and the seed base of the last red run;\n- then `merge_nightly_sometimes_state_census`.\n\nAll 13 tests passed: 8 shards, the 2026-12 seed regression and 4\ntargeted probes, in 1,116 s. The census merge then passed with all four\ntargeted artifacts present. On `main` it fails with `expected 4 targeted\nprobe artifacts, found 3`.\n\n**Other checks:**\n\n- `cargo tfull`: 4,147 passed, 78 skipped.\n- `cargo test --doc`, rustdoc `-D warnings`, and `agent-preflight.py\n--full`: doctests 160 passed; rustdoc clean; preflight passes. `cargo\nclippy --workspace --all-targets -- -D warnings` is clean with no\nfeatures and with `tokio,json`.\n- `pytest scripts/tests`: 3,509 passed, 2 skipped.\n- `public_api_census.py --check`: matches (2,983 symbols).\n- `check-changelog-release-ready.py` and plan hygiene: pass.\n\n## Risks\n\n- **Fragile calibration.** The probe sits on a near-capacity edge whose\nresponse to the rate is non-monotonic (7,825 passes, 7,850 fails). Any\nchange to per-frame demand on that link can break it again. Only the\nnightly runs it, so the break surfaces a day later. The same thing\nhappened here, and it went unnoticed for six nights (#1132, #718).\n- **Oracle.** No assertion was deleted, skipped or loosened. The fixture\nrate changed to restore the probe's own premise, which its unchanged\nassertions check: the zero-fragment Ignore control queues and the\nzero-fragment Obey control does not. A maintainer may prefer a different\ncalibration. That is a one-constant change.\n\n- **Fresh-context review:** no blocking findings. Its should-fixes were\napplied: the code comments no longer claim more than the sweep shows,\nattribution is by bisect, and the 1,471-byte figure is marked as a\ndeduction. Its one out-of-scope finding is #1133: an ignored \"nightly\"\nfragmentation test that no workflow runs is red on `main`.\n\n## Rollback\n\nRevert this commit. The nightly lane goes back to red with the same\nfailure; no production code is involved.\n\n## Related Issues\n\nFixes #1131. Related: #1043, #1085, #1132, #718.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-19T19:17:43Z",
          "tree_id": "82e6615c708ec4497ae82d87e504d00b1e5fc750",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/dfab09ad11a3fe3c58c835a71a0470069b36c60e"
        },
        "date": 1797708625578,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 89,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 26,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 57,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 173,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 63,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 84,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 95,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 147,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 231,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 196,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 259,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 415,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 121,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 172,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 224,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 277,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 282,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 399,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 554,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 254,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 363,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 526,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 658,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 136,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 403,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 612,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 911,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 676,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 691,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 50,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 309,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 34072,
            "range": "± 915",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 154771,
            "range": "± 2822",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27819,
            "range": "± 653",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25222,
            "range": "± 412",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 141677,
            "range": "± 2266",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 135606,
            "range": "± 2086",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 52712,
            "range": "± 664",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 389606,
            "range": "± 8097",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 253870,
            "range": "± 4328",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1722103,
            "range": "± 76093",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "d59f53d2e8006d0bc4441bb4ebf5a6ec9b7e40b8",
          "message": "chore(deps): bump the cargo-workspace group with 5 updates (#1112)\n\nBumps the cargo-workspace group with 5 updates:\n\n| Package | From | To |\n| --- | --- | --- |\n| [serde](https://github.com/serde-rs/serde) | `1.0.229` | `1.0.230` |\n| [getrandom](https://github.com/rust-random/getrandom) | `0.4.3` |\n`0.4.4` |\n| [tracing](https://github.com/tokio-rs/tracing) | `0.1.44` | `0.1.45` |\n| [tokio](https://github.com/tokio-rs/tokio) | `1.54.1` | `1.54.2` |\n| [tracing-subscriber](https://github.com/tokio-rs/tracing) | `0.3.23` |\n`0.3.24` |\n\nUpdates `serde` from 1.0.229 to 1.0.230\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/serde-rs/serde/releases\">serde's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v1.0.230</h2>\n<ul>\n<li>Remove #[automatically_derived] attribute on inherent impls (<a\nhref=\"https://redirect.github.com/serde-rs/serde/issues/3133\">#3133</a>,\nthanks <a href=\"https://github.com/mejrs\"><code>@​mejrs</code></a>)</li>\n<li>Synchronize serde's rust-version with serde_derive's (<a\nhref=\"https://redirect.github.com/serde-rs/serde/issues/3140\">#3140</a>)</li>\n</ul>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/0233d417233589e5429d6235cacdb93d738d543a\"><code>0233d41</code></a>\nRelease 1.0.230</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/b7a429fdd70757cb23353c8f524783efe325a780\"><code>b7a429f</code></a>\nMerge pull request <a\nhref=\"https://redirect.github.com/serde-rs/serde/issues/3140\">#3140</a>\nfrom dtolnay/rustversion</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/698c4be1a591c543e1292d5b26f702b3ddeb2a35\"><code>698c4be</code></a>\nDelete no_serde_derive cfg</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/44f1151361606277b6d26343401afcb509f44ef0\"><code>44f1151</code></a>\nRaise required compiler to Rust 1.71</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/e283db81b44a4090674c5311fece50f5311e1dbb\"><code>e283db8</code></a>\nResolve unnecessary_map_or clippy lint</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/8d71ef271727908a50ac584ef11fe290e17a4bc4\"><code>8d71ef2</code></a>\nRaise required compiler to Rust 1.70</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/4bf6f996f5db8c3235042d1071c9d5754b81013f\"><code>4bf6f99</code></a>\nResolve manual_let_else pedantic clippy lint</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/1dd68591886283332231dd1c4b5d5364f426f144\"><code>1dd6859</code></a>\nRaise required compiler to Rust 1.65</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/14aad223049fc1addbef3b036620d1a179330044\"><code>14aad22</code></a>\nDelete no_core_cstr cfg</li>\n<li><a\nhref=\"https://github.com/serde-rs/serde/commit/e2c99b2ec204edb19e826142606cb2b5a7ae9a6f\"><code>e2c99b2</code></a>\nRaise required compiler to Rust 1.64</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/serde-rs/serde/compare/v1.0.229...v1.0.230\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `getrandom` from 0.4.3 to 0.4.4\n<details>\n<summary>Changelog</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/rust-random/getrandom/blob/master/CHANGELOG.md\">getrandom's\nchangelog</a>.</em></p>\n<blockquote>\n<h2><a\nhref=\"https://github.com/rust-random/getrandom/compare/v0.4.3...v0.4.4\">0.4.4</a>\n- 2026-12-07</h2>\n<h3>Added</h3>\n<ul>\n<li>Apache NuttX support (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/861\">#861</a>)</li>\n<li>Support for <code>target_os = &quot;qnx&quot;</code> via the\n<code>use_file</code> backend (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/884\">#884</a>)</li>\n</ul>\n<h3>Fixed</h3>\n<ul>\n<li>Deprecation warning for <code>libc::INT_MAX</code> <a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/868\">#868</a></li>\n<li>Compilation error caused by custom backend errors when backend is\noverridden using <code>getrandom_backend</code> configuration flag (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/876\">#876</a>)</li>\n<li>Signature of <code>esp_fill_random</code> extern function in\n<code>esp_idf</code> backend (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/885\">#885</a>)</li>\n<li>Handling of unexpected error values in <code>wasi_p1</code> backend\n(<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/885\">#885</a>)</li>\n</ul>\n<h3>Changed</h3>\n<ul>\n<li>Bumped <code>r-efi</code> dependency to v7 (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/869\">#869</a>)</li>\n<li>Removed <code>wasm-bindgen-test</code> dev dependency (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/870\">#870</a>)</li>\n<li>Use <code>libc::getrandom</code> on Redox instead of reading\n<code>/dev/urandom</code> (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/871\">#871</a>)</li>\n<li>Use <code>CCRandomGenerateBytes</code> on macOS instead of\n<code>getentropy</code> (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/879\">#879</a>)</li>\n</ul>\n<h3>Removed</h3>\n<ul>\n<li><code>getrandom::implementation::{u32, u64}</code> attribute macros\n(<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/882\">#882</a>)</li>\n</ul>\n<p><a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/861\">#861</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/861\">rust-random/getrandom#861</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/868\">#868</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/868\">rust-random/getrandom#868</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/869\">#869</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/869\">rust-random/getrandom#869</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/870\">#870</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/870\">rust-random/getrandom#870</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/871\">#871</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/871\">rust-random/getrandom#871</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/876\">#876</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/876\">rust-random/getrandom#876</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/879\">#879</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/879\">rust-random/getrandom#879</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/882\">#882</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/882\">rust-random/getrandom#882</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/884\">#884</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/884\">rust-random/getrandom#884</a>\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/885\">#885</a>:\n<a\nhref=\"https://redirect.github.com/rust-random/getrandom/pull/885\">rust-random/getrandom#885</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/c825e843b9fc1dd4b9b678241faeb4114efc0bf3\"><code>c825e84</code></a>\nRelease v0.4.4 (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/872\">#872</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/1fac18081ed8d15ab2f1b4ced10da6f91e30e6dd\"><code>1fac180</code></a>\nbackends: fix esp_idf FFI signature and wasi_p1 negation (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/885\">#885</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/173262fe9e9c6dd05c40266a66fdf6a6e2193b49\"><code>173262f</code></a>\nAdd support for <code>target_os = &quot;qnx&quot;</code> via the\n<code>use_file</code> backend (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/884\">#884</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/ca83fda92187b0ac1135e122064961e8f46e32a2\"><code>ca83fda</code></a>\nRemove stale doc for <code>getrandom::Error</code> (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/883\">#883</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/4c48f01e13b4cd758bf0a43c137cd8a8337b747b\"><code>4c48f01</code></a>\nRemove <code>implementation::{u32, u64}</code> attribute macros (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/882\">#882</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/97a7d496d9570cc138abd3b8b79690c75a66927f\"><code>97a7d49</code></a>\nUse CCRandomGenerateBytes on macOS (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/879\">#879</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/967752d9889ce890c7ac2c8d304d1748d7911d11\"><code>967752d</code></a>\nFix compilation error caused by custom backend errors on backend\noverride (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/876\">#876</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/6a04900732207b537b2d3ea7bee61ab0a6c6ca9f\"><code>6a04900</code></a>\nUse <code>libc::getrandom</code> on Redox (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/871\">#871</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/efc4daaaf5c7698b4d185d193e0a88fcc4cc6abb\"><code>efc4daa</code></a>\nTweak Web WASM tests (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/870\">#870</a>)</li>\n<li><a\nhref=\"https://github.com/rust-random/getrandom/commit/7ce68004541895b6939c5ed64c8db7e8652e3be8\"><code>7ce6800</code></a>\nBump <code>r-efi</code> dependency to v7 (<a\nhref=\"https://redirect.github.com/rust-random/getrandom/issues/869\">#869</a>)</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/rust-random/getrandom/compare/v0.4.3...v0.4.4\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `tracing` from 0.1.44 to 0.1.45\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/tokio-rs/tracing/releases\">tracing's\nreleases</a>.</em></p>\n<blockquote>\n<h2>tracing 0.1.45</h2>\n<h3>Added</h3>\n<ul>\n<li>Add <code>Instrumented::span_and_inner_pin_mut</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3475\">#3475</a>)</li>\n</ul>\n<h3>Changed</h3>\n<ul>\n<li>Use a function to convert from <code>Level</code> to\n<code>log::Level</code> to reduce the amount of generated code (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3603\">#3603</a>)</li>\n<li>Bump MSRV to 1.71 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3629\">#3629</a>)</li>\n<li>Simplify check for interest before creating events/spans/logging/etc\nin macros (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3626\">#3626</a>)</li>\n<li><strong>core</strong>: Use const initializers instead of\n<code>once_cell</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3314\">#3314</a>)</li>\n</ul>\n<h3>Documented</h3>\n<ul>\n<li>Recommend configuring <code>await-holding-invalid-types</code> lint\n(<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3463\">#3463</a>)</li>\n</ul>\n<p><a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3314\">#3314</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3314\">tokio-rs/tracing#3314</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3463\">#3463</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3463\">tokio-rs/tracing#3463</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3475\">#3475</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3475\">tokio-rs/tracing#3475</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3603\">#3603</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3603\">tokio-rs/tracing#3603</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3626\">#3626</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3626\">tokio-rs/tracing#3626</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3629\">#3629</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3629\">tokio-rs/tracing#3629</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/d7c901a60ce5a4f4875c4952d14c9d32ca71a71c\"><code>d7c901a</code></a>\nchore: prepare tracing 0.1.45 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3710\">#3710</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/501518429e224776e5b1d93f00f857d2ffd581a4\"><code>5015184</code></a>\nchore: prepare tracing-attributes 0.1.32 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3699\">#3699</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/0f4fd7c8b86fc730cbfbcb5ac34e5d40e4e8a160\"><code>0f4fd7c</code></a>\nchore: prepare tracing-core 0.1.37 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3698\">#3698</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/8d4d4d6ceaba222a1fcf94d98f030d2970a26611\"><code>8d4d4d6</code></a>\ncore: don't report out-of-range fields as contained (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3665\">#3665</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/a3d8b7fd3a8bafd1b98f9a6f48418640aab0af8a\"><code>a3d8b7f</code></a>\nsubscriber: record error sources in JSON fields (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3654\">#3654</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/79b80a9095944cef1006ec2893510325e157639d\"><code>79b80a9</code></a>\nsubscriber: format the default timestamp without <code>write!</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3648\">#3648</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/9d0e557728ecb91e467fc29dfe738b9f28cf6684\"><code>9d0e557</code></a>\nappender: document that the rolling appender constructors panic (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3632\">#3632</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/db5e784448bd12429eb94d1e689f5c4b82621944\"><code>db5e784</code></a>\ntracing: simplify check for interest before creating\nevents/spans/logging/etc...</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/87a7a512fb9873b239013a50d1001bb9805d9aca\"><code>87a7a51</code></a>\nchore: bump tracing-attributes to syn 3.0 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3594\">#3594</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/c78ceb065299d1f20ca369e3b6d8ecb1f0b43768\"><code>c78ceb0</code></a>\nattributes: fix duplicate check for <code>parent</code> and\n<code>follows_from</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3630\">#3630</a>)</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/tokio-rs/tracing/compare/tracing-0.1.44...tracing-0.1.45\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `tokio` from 1.54.1 to 1.54.2\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/tokio-rs/tokio/releases\">tokio's\nreleases</a>.</em></p>\n<blockquote>\n<h2>Tokio v1.54.2</h2>\n<h1>1.54.2 (December 11th, 2026)</h1>\n<h3>Fixed</h3>\n<ul>\n<li>rt: abort if dropping a caught panic payload panics (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8869\">#8869</a>)</li>\n<li>rt: handle panicking join wakers in task harness (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8867\">#8867</a>)</li>\n<li>rt: handle panicking <code>LocalSet</code> waker in\n<code>wake_by_val</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8870\">#8870</a>)</li>\n<li>rt: keep <code>current_thread</code> driver when a waker panics\nduring park (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8880\">#8880</a>)</li>\n<li>rt: keep <code>JOIN_WAKER</code> consistent when replacing waker\npanics (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8868\">#8868</a>)</li>\n</ul>\n<h3>Fixed (unstable)</h3>\n<ul>\n<li>io: release cancelled <code>io_uring</code> resources outside the\nring lock (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8785\">#8785</a>)</li>\n<li>rt: fix <code>io_uring</code> shutdown errors (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8634\">#8634</a>)</li>\n</ul>\n<p><a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8634\">#8634</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8634\">tokio-rs/tokio#8634</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8785\">#8785</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8785\">tokio-rs/tokio#8785</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8867\">#8867</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8867\">tokio-rs/tokio#8867</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8868\">#8868</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8868\">tokio-rs/tokio#8868</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8869\">#8869</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8869\">tokio-rs/tokio#8869</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8870\">#8870</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8870\">tokio-rs/tokio#8870</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8880\">#8880</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/pull/8880\">tokio-rs/tokio#8880</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/6eb667dfcfb290b906e40949bb2eccf27a6212fc\"><code>6eb667d</code></a>\nchore: prepare Tokio v1.54.2 (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8904\">#8904</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/3236e2d32516fafcd08853c10db0d78b9ebc6d69\"><code>3236e2d</code></a>\nMerge 'tokio-1.53.4' into 'tokio-1.54.x' (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8903\">#8903</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/4184a654c19d0abd5e8a6ba5c8f1c4820b5acdb9\"><code>4184a65</code></a>\nchore: prepare Tokio v1.53.4 (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8902\">#8902</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/8431ca2e312bc43544928059c1c1f032fa5e8e5e\"><code>8431ca2</code></a>\nMerge 'tokio-1.51.7' into 'tokio-1.53.x' (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8901\">#8901</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/f285e0215ffe334fe135fdfa0ed757a364de9ba6\"><code>f285e02</code></a>\nchore: prepare Tokio v1.51.7 (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8900\">#8900</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/9d7d6cc42b1a70fc716d70f01670eee579245a5c\"><code>9d7d6cc</code></a>\nci: update serde_json in Cargo.lock (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8906\">#8906</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/d4bd70649617552125439d94ed04304624f75d78\"><code>d4bd706</code></a>\nrt: keep current_thread driver when a waker panics during park (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8880\">#8880</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/65c329b2eee0eb62dec4754749f0f9cf30e5874b\"><code>65c329b</code></a>\nrt: handle panicking <code>LocalSet</code> waker in\n<code>wake_by_val</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8870\">#8870</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/9350ba3213cdb066b88c9327cd116da84c4f761e\"><code>9350ba3</code></a>\nrt: handle panicking join wakers in task harness (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8867\">#8867</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tokio/commit/82e70af0bf9c6cf5012461e9ac0dfcba179435d9\"><code>82e70af</code></a>\nrt: keep JOIN_WAKER consistent when replacing waker panics (<a\nhref=\"https://redirect.github.com/tokio-rs/tokio/issues/8868\">#8868</a>)</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/tokio-rs/tokio/compare/tokio-1.54.1...tokio-1.54.2\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\nUpdates `tracing-subscriber` from 0.3.23 to 0.3.24\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/tokio-rs/tracing/releases\">tracing-subscriber's\nreleases</a>.</em></p>\n<blockquote>\n<h2>tracing-subscriber 0.3.24</h2>\n<h3>Added</h3>\n<ul>\n<li>Record error sources in JSON fields (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3654\">#3654</a>)</li>\n</ul>\n<h3>Changed</h3>\n<ul>\n<li>Skip RwLock in EnvFilter span callbacks when no dynamic directives\n(<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3487\">#3487</a>)</li>\n<li>Bump MSRV to 1.71 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3629\">#3629</a>)</li>\n<li>Format the default timestamp without <code>write!</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3648\">#3648</a>)</li>\n</ul>\n<h3>Fixed</h3>\n<ul>\n<li>Propagate <code>on_register_dispatch</code> for\n<code>Option&lt;Layer&gt;</code> and <code>Vec&lt;Layer&gt;</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3478\">#3478</a>)</li>\n</ul>\n<h3>Documented</h3>\n<ul>\n<li>Improve assert message to mention a possible cause of hitting\ncloning a span after it is closed (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3512\">#3512</a>)</li>\n</ul>\n<p><a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3478\">#3478</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3478\">tokio-rs/tracing#3478</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3487\">#3487</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3487\">tokio-rs/tracing#3487</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3512\">#3512</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3512\">tokio-rs/tracing#3512</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3629\">#3629</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3629\">tokio-rs/tracing#3629</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3648\">#3648</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3648\">tokio-rs/tracing#3648</a>\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3654\">#3654</a>:\n<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/pull/3654\">tokio-rs/tracing#3654</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/10f1f242e65818bf17ef9b8d3367853fc58be804\"><code>10f1f24</code></a>\nchore: prepare tracing-subscriber 0.3.24 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3711\">#3711</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/d7c901a60ce5a4f4875c4952d14c9d32ca71a71c\"><code>d7c901a</code></a>\nchore: prepare tracing 0.1.45 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3710\">#3710</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/501518429e224776e5b1d93f00f857d2ffd581a4\"><code>5015184</code></a>\nchore: prepare tracing-attributes 0.1.32 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3699\">#3699</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/0f4fd7c8b86fc730cbfbcb5ac34e5d40e4e8a160\"><code>0f4fd7c</code></a>\nchore: prepare tracing-core 0.1.37 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3698\">#3698</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/8d4d4d6ceaba222a1fcf94d98f030d2970a26611\"><code>8d4d4d6</code></a>\ncore: don't report out-of-range fields as contained (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3665\">#3665</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/a3d8b7fd3a8bafd1b98f9a6f48418640aab0af8a\"><code>a3d8b7f</code></a>\nsubscriber: record error sources in JSON fields (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3654\">#3654</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/79b80a9095944cef1006ec2893510325e157639d\"><code>79b80a9</code></a>\nsubscriber: format the default timestamp without <code>write!</code> (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3648\">#3648</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/9d0e557728ecb91e467fc29dfe738b9f28cf6684\"><code>9d0e557</code></a>\nappender: document that the rolling appender constructors panic (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3632\">#3632</a>)</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/db5e784448bd12429eb94d1e689f5c4b82621944\"><code>db5e784</code></a>\ntracing: simplify check for interest before creating\nevents/spans/logging/etc...</li>\n<li><a\nhref=\"https://github.com/tokio-rs/tracing/commit/87a7a512fb9873b239013a50d1001bb9805d9aca\"><code>87a7a51</code></a>\nchore: bump tracing-attributes to syn 3.0 (<a\nhref=\"https://redirect.github.com/tokio-rs/tracing/issues/3594\">#3594</a>)</li>\n<li>Additional commits viewable in <a\nhref=\"https://github.com/tokio-rs/tracing/compare/tracing-subscriber-0.3.23...tracing-subscriber-0.3.24\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-19T20:58:02Z",
          "tree_id": "1ba51a2d78183205dd3f4b420da5a7ca68e338ed",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/d59f53d2e8006d0bc4441bb4ebf5a6ec9b7e40b8"
        },
        "date": 1797714716596,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 141,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 201,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 284,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 252,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 350,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 529,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 141,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 173,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 201,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 305,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 398,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 572,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 751,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 322,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 438,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 617,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 771,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 108,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 152,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 482,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 752,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1063,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 765,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 758,
            "range": "± 46",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 363,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42947,
            "range": "± 154",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 192244,
            "range": "± 799",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35438,
            "range": "± 111",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32512,
            "range": "± 183",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 179640,
            "range": "± 976",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169517,
            "range": "± 876",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 69327,
            "range": "± 457",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 453662,
            "range": "± 3027",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 317919,
            "range": "± 1590",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1947653,
            "range": "± 55859",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "ae8222a139ec7d898e162d59a0442b547c57a428",
          "message": "perf(sessions): compare checksum reports with a session-owned removal scratch (#1095) (#1135)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1095. With desync detection on, comparing peer checksum reports\nno longer allocates a list per remote endpoint per advance.\n\n**Before.** `compare_local_checksums_against_peers` ran one pass per\nremote endpoint. Each pass created `let mut checked_frames =\nVec::new()`, pushed the frames it was done with (compared, or with an\nincompatible basis token), then consumed the `Vec` to remove those\nframes from the endpoint's pending reports. Any comparing pass\nallocated, and dropping the `Vec` threw the capacity away. A warmed\nN-peer advance that compared reports therefore made N−1 allocations, one\nper endpoint.\n\n**After.** The session owns `checksum_removal_scratch: Vec<Frame>`.\nEvery pass pushes the same frames into it and removes them with\n`drain(..)`, so it is empty between passes and calls and keeps its\ncapacity. Comparisons, metrics, events, verified frames and removals are\nunchanged. Its length is bounded by one endpoint's pending reports,\nwhich `on_checksum_report` caps at\n`ProtocolConfig::max_checksum_history`.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only): skills note,\nPLAN.md\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\nPerformance: removes a steady-state allocation; no API or behavior\nchange.\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main`: \"No mapped verification\nimpact\").\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new fallible or\npanicking production code)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (the allocation contract is red on `main`, green here)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (also with no features)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (the `bug-hunt`\ncoverage-gap line and a `testing` skill note)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not added; see Risks)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**New allocation contract row** (`tests/allocation_contract.rs`,\n`checksum_comparison_reuses_removal_scratch`). This is a differential\ntest. `warmed_mesh_desync_compare_stats` builds an in-memory N-peer mesh\nwith `DesyncDetection::On { interval: 1 }` and measures peer 0's next\n`add_local_input` + `advance_frame`. Peer 0's socket has a `ReportGate`:\n\n- **Delivered run:** the gate holds inbound `ChecksumReport`s back while\nthe mesh advances `batch` frames, then releases them before polling.\nEach endpoint's reports therefore reach peer 0 in one receive batch.\nThis is needed because `advance_frame` polls the socket itself, so\nreports otherwise arrive one advance at a time.\n- **Control run:** the gate discards every report. Inputs, saves, local\nchecksum history and checksum sends are the same in both runs.\n\nEqual allocation stats between the two runs mean the comparison\nallocates nothing after warm-up. The test also asserts these witnesses:\n\n- the control compares nothing;\n- the delivered run compares 1..=`batch` reports from every endpoint, at\nleast 2 when `batch` is 4, and the per-endpoint counts sum to the\n`checksums_compared` delta;\n- the warm-up already compared reports;\n- a repeat run gives identical results.\n\n**Red, on `main` (dfab09ad) with only the test added** (`cargo nextest\nrun --test allocation_contract`). The delivered run allocates exactly\none 16-byte block (a `Vec<Frame>` at capacity 4) more per remote\nendpoint:\n\n| N | batch | reports per endpoint | delivered (allocs / bytes) |\ncontrol |\n| --- | --- | --- | --- | --- |\n| 2 | 1 | [1] | 3 / 70 | 2 / 54 |\n| 2 | 4 | [4] | 3 / 70 | 2 / 54 |\n| 4 | 1 | [1, 1, 1] | 9 / 210 | 6 / 162 |\n| 4 | 4 | [4, 3, 3] | 9 / 210 | 6 / 162 |\n| 8 | 1 | [1 ×7] | 22 / 778 | 15 / 666 |\n| 8 | 4 | [4, 4, 4, 4, 4, 3, 3] | 22 / 778 | 15 / 666 |\n\n**Green:** every row is equal to its control.\n\n**Unit test:**\n`checksum_comparison_removes_each_endpoints_frames_and_empties_its_scratch`.\nTwo endpoints have different pending frames, some not yet confirmed.\nEach removes only its own compared frames; the scratch is empty after\neach call and keeps its capacity on the next. **Mutation:** replacing\n`drain(..)` with `iter()`, so the scratch is never emptied, fails it\nwith \"the scratch must be empty between comparisons\".\n\n**Bench rows** (`benches/h16p_mesh.rs`, informational group `H-16P hot\npath`). `desync_compare/N/batch` runs `DesyncDetection::On { interval: 1\n}` with a checksum on every save. While a cycle advances its batch, the\nmesh sockets hold `ChecksumReport`s and release them in one receive, so\neach comparison pass covers about `batch` reports per endpoint.\n`assert_reports_batched` checks this before timing: with the hold off,\nN=8 batch=4 leaves `[1, 1, 1, 1, 1, 2, 2]` pending and the check fails.\n`batched_receive/N/k=1` (desync off) is the control. The handoff's k=2\nand k=4 rows are dropped because they never delivered k-frame batches\n(#1094).\n\nMethod: two release binaries, each built with this branch's bench file,\none on `main` and one on this branch. The arms ran interleaved 3 times,\neach pinned with `taskset -c 2`, with `--warm-up-time 2\n--measurement-time 5`, on the `ac5b7a6d` bench code. Values are\nCriterion medians in µs.\n\n| Row | main (3 runs) | this PR (3 runs) | Δ best | Δ median |\n| --- | --- | --- | --- | --- |\n| `batched_receive/N=8/k=1` (control) | 62.9, 66.4, 47.6 | 65.5, 62.0,\n49.5 | +4.1% | −1.3% |\n| `desync_compare/N=8/batch=1` | 86.5, 89.6, 71.3 | 88.3, 66.1, 65.0 |\n−8.8% | −23.6% |\n| `desync_compare/N=8/batch=4` | 293.2, 256.0, 221.6 | 298.8, 235.5,\n215.7 | −2.7% | −8.0% |\n| `batched_receive/N=16/k=1` (control) | 293.1, 237.2, 220.1 | 305.1,\n241.4, 217.2 | −1.3% | +1.8% |\n| `desync_compare/N=16/batch=1` | 380.5, 337.0, 273.4 | 355.2, 290.7,\n274.8 | +0.5% | −13.7% |\n| `desync_compare/N=16/batch=4` | 1210.9, 1272.9, 904.3 | 1313.6, 932.1,\n935.7 | +3.1% | −22.7% |\n\n**Wall-clock timing does not resolve the effect.** On this power-managed\ndevcontainer, the same binary varies by up to 40% between runs (the\nuntouched N=16 control: 217–305 µs). The best-of-3 deltas run from −8.8%\nto +4.1%, controls included, and the slow runs dominate the medians.\nFour rounds, two before the report hold and two after, all agree: no\ndifference stands out from the noise, and the handoff prototype's 11–14%\nis not reproduced. A rough estimate puts the true effect near 3% (N−1\nallocate/free pairs per comparing advance). Callgrind cannot attribute\ncosts because the bench executable is stripped. The verified claim is\nthe allocation one: N−1 fewer allocations per comparing advance.\n\n**Other checks:**\n\nAll on the rebased head (`053f879d`, on `d59f53d2`). The commits after\nit (94350739, 2265eb0d, b68705f6, ac5b7a6d) change only the bench and a\nskill; on each, no-feature clippy, `cargo c` and changed-file preflight\nare clean.\n\n- `cargo tfull`: 4,148 passed, 78 skipped. `cargo test --doc`: 160\npassed (on the pre-rebase head). Rustdoc `-D warnings` clean (on the\npre-rebase head).\n- `cargo clippy --workspace --all-targets -- -D warnings` with no\nfeatures, and `cargo c` (`tokio,json`): clean.\n- `cargo nextest list --all-targets`: lists, so the bench setup builds.\n- `agent-preflight.py --full --auto-fix`: passes. `pytest -q\nscripts/tests`: 3,509 passed, 2 skipped.\n- `model-impact.py affected --base origin/main`: no mapped impact.\n`public_api_census.py --check`: matches (2,983 symbols).\n`check-changelog-release-ready.py`, plan hygiene and skills validation:\npass.\n- Cross-platform: no wire, hash, float or time change. The fix is a\n`Vec` reuse in session code, which the PR's WASM and cross-arch lanes\nbuild.\n\n## Risks\n\n- **Test fixture.** The differential depends on the control run\ndiffering only in reports. The witnesses (the control compares nothing,\nevery endpoint compares 1..=batch, warm-up compared) and the control's\nabsolute ceiling make a broken premise fail loudly instead of passing.\n- **Changelog.** No entry. `[Unreleased]` is at its 24-entry release\nbudget (`check-changelog-release-ready.py`), and every entry is within\n25 characters of the 280-character cap, so none can absorb this one. The\nchange has no API or behavior effect, and its wall-clock effect is\nwithin the bench noise. A maintainer can ask for it to be folded into an\nexisting entry.\n- **Memory.** The scratch keeps its high-water capacity: at most\n`max_checksum_history` frames (4 bytes each) per session.\n\n- **Fresh-context review** (a subagent given the diff and this\nexplain-back, no build): no blocking findings. Applied in `053f879d`:\nmatch reports by `MessageKind` through `__internal::message_metadata`,\nnot `Debug` text; hold the control frame to the desync-off send ceilings\n(2/54, 6/162, 15/666), so an allocation made with or without reports\ncannot cancel out; doc fixes. Declined: a CHANGELOG entry (budget,\nabove).\n- **Review round 1** (the OpenAI review bot, CodeRabbit):\n`advance_frame` polls the socket itself, so the bench's `batch=4` rows\ncompared about one report per endpoint per advance. Fixed by the report\nhold (94350739) and the `assert_reports_batched` witness (2265eb0d);\nb68705f6 corrects the bug-hunt coverage line.\n- **Review round 2:** CodeRabbit kept its request open for the\n`batched_receive` k>1 rows, which have the same flaw, and the review bot\nfound that the Off rows saved checksums during warm-up. Both are fixed\nin ac5b7a6d, the third CI round (operator sign-off is in the PR\ncomments).\n\n## Rollback\n\nRevert this commit. The comparison goes back to one allocation per\nendpoint per comparing advance; nothing on the wire or in the public API\nchanges.\n\n## Related Issues\n\nFixes #1095. Related: #1094 (the next queue item; its rows are in the\nsame bench group), #903.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T00:03:24Z",
          "tree_id": "10362f70600b5d2b8d4495b226fc615deaf52bb2",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ae8222a139ec7d898e162d59a0442b547c57a428"
        },
        "date": 1797725916151,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 124,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 188,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 228,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 382,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 101,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 123,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 189,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 246,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 361,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 509,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 233,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 314,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 462,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 588,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 392,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 606,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 849,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 607,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 620,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 296,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32626,
            "range": "± 182",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 150538,
            "range": "± 856",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26688,
            "range": "± 481",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24730,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137230,
            "range": "± 665",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 129687,
            "range": "± 513",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50163,
            "range": "± 283",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 373682,
            "range": "± 902",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 239878,
            "range": "± 908",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1613628,
            "range": "± 65231",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 48323,
            "range": "± 177",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 60840,
            "range": "± 1631",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 209790,
            "range": "± 3248",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 234621,
            "range": "± 1623",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 288020,
            "range": "± 3386",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 956456,
            "range": "± 32898",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "6cbe4e0b794cd9abeba4859c20d21d07da182267",
          "message": "perf(protocol): keep every input buffer a batched ack frees (#1094) (#1136)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1094. When one receive retires several pending frames, an\nendpoint now keeps every input buffer the ack frees. The sends after a\nbatched ack no longer allocate.\n\n**Before.** `apply_classified_ack_frame` pops every pending frame at or\nbelow the ack. For each one it swapped the popped frame into\n`last_acked_input` and stored the replaced buffer as `spare_input_bytes:\nOption<Vec<u8>>`, which dropped the previous spare. `send_encoded_input`\ntook that single spare or allocated a new `Vec`. An ack that retired k\nframes (a cumulative ack, or k acks in one receive) therefore kept one\nbuffer and dropped k−1. Each of the next k−1 sends then allocated a new\ninput buffer for every remote endpoint.\n\n**After.** `spare_input_buffers: Vec<Vec<u8>>`. The ack loop keeps every\nreplaced buffer through `keep_spare_input_buffer`, which stops at\n`pending_output_limit` buffers. `send_encoded_input` pops one (LIFO) or\nallocates as before. The queued bytes, the wire bytes and the ack logic\nare unchanged. Only the heap block behind a queued `InputBytes` differs.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only): bug-hunt skill\ncoverage note, PLAN.md\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests): allocation contract, protocol\nunit tests, bench rows\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\nPerformance (allocation) fix with no API or behaviour change.\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main`: \"No mapped verification\nimpact\").\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no new fallible or\npanicking production code; the pool's `push` is capped by a validated\nconfig value)\n- [x] I have added tests that prove my fix is effective or my feature\nworks (the new allocation contract is red on `main` and green here)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (also with no features)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly (rustdoc on the field\nand helper, the `bug-hunt` coverage note)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not added; see Risks)\n- [ ] I have updated relevant examples in the `examples/` directory\n(N/A)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**New allocation contract** (`tests/allocation_contract.rs`,\n`batched_acks_reuse_every_input_buffer`).\n\n`warmed_mesh_batched_ack_send_stats(N, k)` builds an in-memory N-peer\nmesh. Peer 0's socket has an `InboundGate`, generalized from #1095's\n`ReportGate` to a list of message kinds. It holds inbound `Input` and\n`InputAck`, since every `Input` carries the sender's newest ack. Each\ncycle:\n\n1. Peer 0 advances k frames with its acks held.\n2. Every remote advances k frames. Each remote's first `Input` acks all\nk.\n3. The hold is released and the mesh polls, so one receive retires k\nframes from every endpoint.\n\nSix warm-up cycles each assert that k frames per endpoint were pending\nat release and none afterwards. Then peer 0's next k advances are\nmeasured one by one, with outbound dropped as in the #893 mesh-send\nfixture, and each must request exactly one `AdvanceFrame`. The fixture's\nprediction window is 16: while the hold lasts, peer 0's confirmed frame\nstays k+1 behind, so at k=4 its fourth advance runs 8 frames ahead, and\nthe default window refuses that.\n\nAssertions:\n\n- The first advance after the ack is held to the desync-off send\nceilings: 2/54, 6/162 and 15/666 at N=2/4/8, the same ceilings as the\nexisting mesh-send contract.\n- Every later advance matches the first in allocation operations and in\nbytes still allocated when it returns. Later packets carry one more\npending frame and are a few bytes longer, but those buffers are freed\nwithin the advance.\n\n**Red, on `main` (ae8222a1) production code with this test** (`cargo\nnextest run --test allocation_contract`). Every k=2 and k=4 case fails.\nEach advance after the first makes one more allocation and keeps 4 more\nbytes per remote endpoint, which is the new input buffer. k=1 passes, as\nit should: one spare covered it.\n\n| N | k | first advance (allocs / bytes still allocated) | each later\nadvance |\n| --- | --- | --- | --- |\n| 2 | 2, 4 | 2 / 0 | 3 / 4 |\n| 4 | 2, 4 | 6 / 0 | 9 / 12 |\n| 8 | 2, 4 | 15 / 64 | 22 / 92 |\n\n**Green:** every later advance equals the first.\n\n**Protocol unit tests** (`src/network/protocol/tests.rs`):\n\n- `send_encoded_input_matches_send_input_across_acks`: the five-frame\nack now keeps five buffers, frame 7 reuses one, and four are left. Every\nack must keep as many buffers as frames it retires.\n- `ack_keeps_at_most_pending_output_limit_spare_buffers` (new): limit 3,\ntwo buffers already kept, an ack retiring three frames leaves exactly\nthree. Per the fresh-context review, a missing cap ends at 5 and an\noff-by-one cap at 4.\n- `send_encoded_input_when_not_running_does_nothing`: a refused send\nkeeps the pool intact.\n\n**Bench rows** (`benches/h16p_mesh.rs`, informational group `H-16P hot\npath`):\n\n- `batched_ack/N={8,16}/k={1,2,4}` (new): a `Hold` mode replaces #1095's\nchecksum-only flag, and these rows hold `Input` and `InputAck` at every\nsocket for the batch. An owed ack rides on the peer's next `Input`\n(#1035), which the next batch holds, so a batch's acks land with the\nnext release.\n- `assert_acks_batched` checks the steady state before timing: every\nsession advances the batch; session 0 has k frames pending per endpoint\nbefore the advances, 2k before the release and k after it. Probe: with\n`Hold::Nothing` it fails at the first steady cycle (pending 0 → 1 → 0).\n- The unheld `batched_receive/k=1` control and the `desync_compare` rows\nare unchanged.\n\nMethod: two release binaries built from the same bench file, one with\n`transport.rs` and `mod.rs` from `main` and one with this fix, run\ninterleaved 3 times each, pinned with `taskset -c 2`, `--warm-up-time 2\n--measurement-time 5`. Criterion medians in µs. The rows were measured\nunder their earlier name, `batched_receive/k=*`, with the same held\nfixture. The rename and the restored unheld control came after the run.\n\n| Row | main (3 runs) | this PR (3 runs) | Δ best | Δ median |\n| --- | --- | --- | --- | --- |\n| `batched_ack/N=8/k=1` (control) | 43.9, 43.8, 43.4 | 45.9, 44.6, 44.4\n| +2.3% | +1.7% |\n| `batched_ack/N=8/k=2` | 87.3, 82.7, 78.6 | 77.8, 76.7, 76.4 | −2.8% |\n−7.2% |\n| `batched_ack/N=8/k=4` | 171.4, 151.4, 152.2 | 156.7, 148.8, 146.4 |\n−3.3% | −2.3% |\n| `batched_ack/N=16/k=1` (control) | 212.7, 192.0, 188.8 | 208.6, 201.7,\n201.6 | +6.8% | +5.0% |\n| `batched_ack/N=16/k=2` | 362.1, 377.4, 369.2 | 349.7, 343.8, 349.5 |\n−5.0% | −5.4% |\n| `batched_ack/N=16/k=4` | 689.8, 700.4, 689.2 | 641.8, 644.6, 673.4 |\n−6.9% | −6.6% |\n\nThe k>1 rows improve by 2–7%. The unchanged k=1 controls moved +2% to\n+7%, so the effect is about the size of this machine's noise. That\nmatches the P2 classification already on #1094 (the earlier prototype\nbench rows never delivered k-frame batches). The claim this PR verifies\nis the allocation one: no input-buffer allocation after a batched ack.\n\n**Other checks** (on 4a8c6980 unless noted):\n\n- `cargo tfull`: 4,149 passed, 78 skipped. `cargo test --doc`: 160\npassed. Rustdoc `-D warnings` (`hot-join,tokio,json,sync-send`, private\nitems): clean. These three ran before the review edits, which touch only\ntests, the bench and doc comments.\n- `cargo clippy --workspace --all-targets -- -D warnings` with no\nfeatures, and `cargo c -- -D warnings`: clean.\n- `agent-preflight.py --full --auto-fix`: 33 checks pass. `pytest -q\nscripts/tests`: 3,509 passed, 2 skipped.\n- `model-impact.py affected --base origin/main`: no mapped impact.\n`public_api_census.py --check`: matches (2,983 symbols).\n`check-changelog-release-ready.py`, plan hygiene,\n`check-unbounded-alloc.py`, skills validation and `typos`: pass.\n- `cargo test --release --bench h16p_mesh -- \"H-16P hot path\"`: all 12\nrows' fixtures and witnesses pass.\n- Cross-platform: no wire, hash, float or time change. `cargo check\n--target wasm32-unknown-unknown --no-default-features`: clean. The new\ntest compares advances within one run, so it does not depend on pointer\nwidth.\n\n## Risks\n\n- **Memory.** Each endpoint's pool keeps its high-water mark, at most\n`pending_output_limit` buffers (128 by default), each one frame of input\nlong. After a long stall, an endpoint keeps up to that many small\nbuffers until later sends reuse them. Before, it kept one. On a\nspectator relay, `enqueue_replicated_input` queues fresh buffers while\nthe pool is non-empty, so queue plus pool can approach twice the limit\nthere. It is still bounded by validated config. (Fresh-context review.)\n- **Test fixture.** The test compares advances within one run, so its\npremise is that later advances differ only in pending-frame count. The\nfirst-advance ceilings, the per-cycle hold witnesses, the\none-`AdvanceFrame` check and the repetition check make a broken premise\nfail loudly.\n- **Changelog.** No entry, as with #1095 (#1135). `[Unreleased]` is at\nits 24-entry release budget and its longest entry is at the\n280-character cap (`check-changelog-release-ready.py`). #893, the\nnatural entry to fold into, has already shipped. The change has no API\nor behaviour effect. A maintainer can ask for an entry once the weekly\nrelease empties the section.\n- **Fresh-context review** (a subagent given the diff and an\nexplain-back, no build): nothing blocking. Applied: the first advance is\nheld to the send ceilings, so k=1 asserts something and an\nalways-allocating send fails; the unheld `batched_receive/k=1` row (the\n`desync_compare` control) is restored, and the held rows are named\n`batched_ack`; a doc correction on `keep_spare_input_buffer`.\n\n## Rollback\n\nRevert this commit. Sends after a batched ack go back to allocating one\ninput buffer per endpoint per frame after the first. Nothing on the wire\nor in the public API changes.\n\n## Related Issues\n\nFixes #1094. Related: #893 (the shared encoding whose spare this\nextends), #1095 / #1135 (the report gate and bench group this extends),\n#903 (production queue).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T01:26:43Z",
          "tree_id": "fffc115b264ee27818e0273f86faab20bd0c8063",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6cbe4e0b794cd9abeba4859c20d21d07da182267"
        },
        "date": 1797730753442,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 51,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 71,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 148,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 214,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 77,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 138,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 180,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 200,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 238,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 288,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 205,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 287,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 374,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 60,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 374,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 614,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 924,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 434,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 425,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 11,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 208,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 23235,
            "range": "± 61",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 106458,
            "range": "± 2290",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 19143,
            "range": "± 153",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 17527,
            "range": "± 128",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 98011,
            "range": "± 1155",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 95667,
            "range": "± 1176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 36106,
            "range": "± 154",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 331781,
            "range": "± 9759",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 169990,
            "range": "± 1156",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1415507,
            "range": "± 35663",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 34550,
            "range": "± 132",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 36312,
            "range": "± 286",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 64369,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 122500,
            "range": "± 2091",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 43240,
            "range": "± 474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 145895,
            "range": "± 1213",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 165698,
            "range": "± 674",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 172362,
            "range": "± 1222",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 306681,
            "range": "± 817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 577831,
            "range": "± 5992",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 204688,
            "range": "± 4625",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 672914,
            "range": "± 7561",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "cd9825bf4fbac4c562f4fda7e56066f0fe5f3b82",
          "message": "fix(sessions): a failed-closed session confirms no frame its pending rollback would fix (#1137) (#1139)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Fix #1137, the bug that turned `CI - Simulation Tests\n(Nightly)` red on `main` (dispatch 50560827564). A session that fails\nclosed must not report a frame as confirmed when the rollback that would\ncorrect it can no longer run.\n\n**Bug.** `enter_fail_closed_disconnect_state_at` latched the session's\nconfirmed ceiling at the confirmation fold. A failed-closed session\nrefuses every later `advance_frame`, so a rollback still pending at the\nlatch never runs. The states it would have corrected stay speculative,\nyet `confirmed_frame()` (and the replay export, bounded by the same\nfold) report them as final.\n\nA live `remove_player` target reaches this when the survivor's held\ninputs and the removal commit arrive in one poll. The unknown-commit arm\nin `coordinated_drop_transfer.rs` then fails closed at the fold.\nInstrumented on a 2-peer held-link schedule:\n\n```text\ntarget fail-closed: fold=Frame(101) first_incorrect=Frame(96) current=Frame(103) cut=Frame(101)\n```\n\nThe target exposed frames 97 to 101, whose states came from predicted\ninputs. Those frames are below the certified cut, so they are shared\nhistory, and the oracle reports `StateDivergence` against the survivor.\nNightly seed 50560827564165 is the same failure at frames 1737 to 1740.\n\n**Fix.** The helper every fail-closed path uses now caps the latched\nceiling at `check_simulation_consistency(disconnect_frame)`, the first\nframe that `advance_frame` would roll back to, whenever that is\nnon-NULL. Nothing else changes. Failed-closed sessions already stop\nproducing coordinated-drop reports, so the lower value only affects what\nthe session exposes as confirmed.\n\nClassification: product bug, P0 under the bug-hunt rubric (desync /\nwrong rollback in a supported configuration). Reach is limited to the\nremoved target's exposed history. Red evidence was recorded on #1137\nbefore this PR (comment 7878787348).\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed (`python3\nscripts/verification/model-impact.py affected --base origin/main`: \"No\nmapped verification impact\")\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::p2p_session::tests::failing_closed_with_a_pending_rollback_does_not_confirm_its_speculative_frames`:\nuses the #918 fixture and asserts its preconditions first (fold 3;\npending rollback from 2 or 1). It covers a misprediction, a pending\ndisconnect re-simulation, both together, and a nothing-pending control\nthat keeps the requested ceiling. **Red on main:** `left: Frame(3)\nright: Frame(2)`.\n-\n`simulation::partition_sweep::live_target_failing_closed_with_a_pending_rollback_confirms_no_speculative_frame`:\na 2-peer clean mesh with `Hold 1->0` at step 100 and `GracefulRemove {\nby: 1, target: 0 }` at 106 or 104, the hold released at 128 or 140, 400\nsteps, live target. It asserts a clean oracle, a retired `Synchronizing`\ntarget, a `Running` survivor that keeps confirming, and a reproducible\ntrace. It also pins the target's frontier at frame 96, the first\nsurvivor input it predicted once the hold began. That pin is the\nnon-vacuity witness that the row still latches with the rollback\npending. **Red on main in both rows:** `final_confirmed=[101, 395]` with\n`StateDivergence` at frames 97 to 100, and `[99, 395]` at frames 97 to\n99.\n- Hand mutants, both killed by the unit test: inverting the NULL check\n(the control case fails) and dropping the `disconnect_frame` term (the\ndisconnect case fails, `left: Frame(3) right: Frame(1)`).\n\n**Validation (cd97efe1, local devcontainer, 8 cores):**\n\n- `cargo nextest run --workspace --features tokio,json`: 4,151 passed,\n78 skipped (4,149 before).\n- `cargo nextest run --features hot-join`: 4,101 passed, 78 skipped.\n- `cargo test --doc`: 160 passed. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--no-deps --features hot-join,tokio,json,sync-send\n--document-private-items`: clean.\n- `cargo clippy --workspace --all-targets -- -D warnings` (no features)\nand with `--features tokio,json`: clean. `cargo check --target\nwasm32-unknown-unknown --lib`: clean.\n- **Nightly lane, seed base 50560827564 (the red dispatch):** the full\nCI fleet filter (8 seed shards plus the 5 targeted probes) gives 13/13\npassed in 307 s on cd97efe1 (and on 6a2caab2), and\n`merge_nightly_sometimes_state_census` passes. Shard 1 failed with 4\n`StateDivergence` before the fix.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: 34 PASS, no\nchanges. `pytest scripts/tests`: 3,509 passed, 2 skipped. Hand mutants\nre-run on the final helper are killed. `public_api_census.py --check`:\nmatches (2,983). `check-changelog-release-ready.py`: 24 entries, max\n280.\n\n**Cross-platform:** this touches session membership (sessions/hot-join\ngate). The change is a `Frame` minimum with no float, width or time\ndependence. The wasm32 check ran locally. The Godot and wasm-browser\nlanes run in this PR's CI and the merge queue.\n\n## Risks\n\n- `confirmed_frame()` on a failed-closed session can now report a lower\nframe than the fold did, at most `max_prediction` frames lower and only\nwhen a rollback was pending. It is already documented as non-monotonic,\nand the rustdoc now states this cap. A failed-closed target's replay\nexport stops at the same frame rather than pairing real inputs with\nspeculative checksums.\n- CAP/PACELC: membership/confirmation (PC/EC). The posture is unchanged:\nthe session still fails closed and only exposes less.\n- Not covered, filed as #1138: (1) the dropped-rollback path\n(`fail_closed_if_rollback_dropped`, #918) still over-claims, because its\npredictions were already reset, and fixing it would truncate the replay\nframes #933 deliberately keeps; (2) a re-simulation that disconnect\nknowledge arms *after* the latch. Both need the cap re-applied in\n`confirmed_frame_fold`. That symbol is mapped to the coordinated-barrier\nand double-failure-relay models, so it needs a model update or a\nmaintainer waiver. I tried a read-time cap during review and backed it\nout; the cost is recorded on #1138.\n- CHANGELOG `[Unreleased]` is at its 24-entry cap, so the entry is\nfolded into the related #933 line (280 chars).\n\n## Rollback\n\nRevert the squash commit. The only production change is the cap\n`enter_fail_closed_disconnect_state_at` applies through\n`cap_at_pending_rollback`. No wire, API or config change is involved.\n\n## Review\n\nA fresh-context reviewer read the diff and the explain-back, without\nbuilding. They found nothing Critical or Major. Their Minor findings are\naddressed in cd97efe1: the doc scope, the test-comment wording, and the\nrow's non-vacuity witness. The later-armed-rollback variant moves to\n#1138 (see Risks). The reviewer also confirmed the frame arithmetic (the\nceiling may be the first re-simulated frame `F`, since cell `F` holds\nthe state before frame `F` and is reloaded unchanged), checked all 20\nfail-closed call sites (none hands rollback requests to the application\nafter latching), and confirmed that no consumer misbehaves on the lower\nvalue.\n\n## Related Issues\n\nFixes #1137. Follow-up: #1138.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T03:13:17Z",
          "tree_id": "64f46f54173110a1cec78180c3a4fcf9c3be5578",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cd9825bf4fbac4c562f4fda7e56066f0fe5f3b82"
        },
        "date": 1797737345127,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 67,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 148,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 286,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 254,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 377,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 531,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 140,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 152,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 187,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 274,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 333,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 420,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 477,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 576,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 771,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 323,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 438,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 620,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 793,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 152,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 433,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 708,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1024,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 746,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 743,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 362,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43995,
            "range": "± 574",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 193411,
            "range": "± 1238",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35902,
            "range": "± 1080",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 33247,
            "range": "± 159",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 180036,
            "range": "± 1199",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169488,
            "range": "± 598",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 70342,
            "range": "± 461",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 444561,
            "range": "± 3975",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 318388,
            "range": "± 1668",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1881890,
            "range": "± 77475",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 67028,
            "range": "± 157",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 70878,
            "range": "± 285",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 122740,
            "range": "± 262",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 230913,
            "range": "± 1797",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 85070,
            "range": "± 276",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 281833,
            "range": "± 1000",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 308357,
            "range": "± 1083",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 321077,
            "range": "± 1667",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 547540,
            "range": "± 2636",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1021319,
            "range": "± 5929",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 376502,
            "range": "± 2421",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1207136,
            "range": "± 6643",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "2b2ce4832eedbbee26dfb4d35a465618fa90bb3d",
          "message": "test(simulation): restage B4's live floor round on a single failed link (#1016) (#1143)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** #1016: since #995 the double-failure floor round runs only\nwhile a drop is unsettled, so census row B4 lost its end-to-end checks:\na low `FloorReply` lie wedging the observer by exactly the lie, and a\nhigh lie releasing it early, bounded by the truthful status term. This\nrestores the exact wedge end to end where the round is engaged again. A\nhigh lie is shown inert there, but this staging can't observe the status\ncap or early release; see \"Not restored\".\n\n**Staging.** The link between the pruned origin (peer 0) and the\nobserver (peer 3) fails both ways at step 50. Since #1126 the mesh\nremoves only peer 0. The observer's round is engaged at step 178, fresh\nover steps 179–181, and off at 182 once both relays report the drop\nsettled. The new row\n`hostile_floor_reply_lie_has_exact_wedge_while_the_round_runs` probes at\nstep 180 with a lie window of 150–180:\n\n| Run | Observer confirmed | Liar floor / status | Consumed term\n(diagnostic) | Target bound |\n| --- | --- | --- | --- | --- |\n| control | 76 | 76 / 76 | 76 | 76 |\n| −12 | **64** (exactly −12) | 64 / 76 | 64 | 64 |\n| +12 | 76 (unchanged) | 88 / 76 | 76 | 76 |\n\nThe removed peer 0 is killed at step 200, as a `GracefulRemove` target\nleaves the harness, so the oracle doesn't hold a process outside the\nmesh to liveness. All three runs pass the oracle and recover within B.\nThe #995 `…_is_inert_after_the_drop_settles` row is kept unchanged; its\ndoc now points at the new row.\n\nThe \"consumed term\" column comes from `diagnostic_hostile_gossip`, which\nrecomputes `min(status, floor)` itself. The production fold is observed\nonly through the target bound and the confirmed frame. For a connected\ntarget the bound is `min(local receipt, gossip)`, and the observer's own\nreceipt (76) already bounds the slot. So the +12 run shows the lie is\ninert, not that production caps it. The cap is pinned at unit level (see\nthe M3 row below).\n\n**Not restored (#1142).** Before #995, B4 also showed a high lie\nreleasing confirmation early: control floor < status. In the only window\nwhere the round runs, the mesh is stalled at the prediction cap, so\nfloor ≥ status and early release can't be staged. The hot-join partition\nrow's open-`FloorRequest` staging can't come back either: the rearmed\nslot is reserved, which keeps the gate off. #1142 records the seven\nstagings I probed. That includes withholding\n`DropCommit`/`DropReport`/`DropBackfill` toward one relay, which refutes\nthe first route suggested on #1016: a relay that misses every\n`DropCommit` still certifies the drop from the other participants'\nreports.\n\n**Also.** The `RelayDisengage_WitnessReengage.cfg` comment now names the\nwitness's two re-engage causes (#1017 review nit, folded into #1016).\nThe threat model's B4 residual-risk row now says what is measured.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main`: no mapped verification\nimpact)\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (state which below)\n\nNo proof changed. The `.cfg` edit is comment-only; `verify-tla.sh\nRelayDisengage` still gives 6 passed, including\n`RelayDisengageWitnessReengage` (expected violation found).\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n(`docs/threat-model.md` B4 row)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(not user-facing: test and doc only)\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `tests/simulation/census.rs`: new\n`hostile_floor_reply_live_round_schedule` and row\n`hostile_floor_reply_lie_has_exact_wedge_while_the_round_runs`; doc\ncross-reference on\n`hostile_floor_reply_lie_is_inert_after_the_drop_settles`.\n\n**Red evidence (hand mutants in `src/sessions/p2p_session/lifecycle.rs`,\nrestored and `cmp`-checked after each):**\n\n| Mutant | New row | #995 inert row |\n`diagnostic_hostile_gossip_applies_every_fold_gate` |\n| --- | --- | --- | --- |\n| M1 `consume_round_floor = relay_topology && false` | **killed** |\nsurvives | killed |\n| M2 relay gate never engages (`… && false`) | **killed** | killed |\nkilled |\n| M4 `min(status, max(status, floor))` (low floor ignored) | **killed**\n| survives | killed |\n| M3 cap removed (`min(status, floor)` → `floor`) | survives | survives\n| survives |\n\nM3 is masked end to end: the observer's own receipt bounds a connected\ntarget (`min(local receipt, gossip)`), so an uncapped relay term cannot\nraise the bound. `--lib` kills it in\n`remote_slot_confirmed_bound_disconnected_relay_ignores_stale_high_floor`\nand `confirmed_frame_disconnected_relay_ignores_stale_high_floor`\n(2,311/2,313 passed under M3).\n\n**Review round 1 (34e7f913).** The fresh-context reviewer (Major) and\nCodeRabbit's linked-issue check found that the first commit overclaimed\nthe status cap: the row was named `…_exact_wedge_and_status_cap_…`, and\nits docs and the threat model said it measured the cap. M3 passes the\nrow, so it doesn't. The row is renamed, its docs and the threat-model\nrow now claim only the exact wedge (plus an inert high lie), and the\ncontrol assertion that restated the diagnostic is dropped. Re-run on\n34e7f913: M1 and M4 fail the row at the target-bound assertion\n(`Some(76)` vs `Some(64)`); M3 passes it, as documented. Both B4 rows\npass with and without `hot-join`. `cargo tfull` 4,152 passed; no-feature\nclippy clean; preflight `--full` passed.\n\n**Review round 2 (fresh-context, delta 70b6470e..34e7f913).** No\nCritical or Major finding left. Its Minor was this body's stale test\nname, now fixed. The rest is left for #1142 rather than a third CI\nround: one labelled diagnostic self-check that is tautological, an\nassertion message, no unit test for a *connected* relay's high floor\n(the cited tests use a disconnected relay, and both paths share one\n`min`), and the masking premise not yet asserted.\n\n**Validation (70b6470e):**\n\n- `cargo fmt --all -- --check`; `cargo c`; `cargo clippy --workspace\n--all-targets -- -D warnings` (no features): clean\n- `cargo tfull`: 4,152 passed, 78 skipped (+1)\n- `cargo nextest run --test simulation census::`: 18/18; both B4 rows\nalso pass with `--features hot-join`\n- `cargo test --doc`: 160 passed; rustdoc `-D warnings`\n(hot-join,tokio,json,sync-send, private items): clean\n- `python3 -m pytest -q scripts/tests`: 3,535 passed, 2 skipped\n- `agent-preflight.py --full --auto-fix`: all passed;\n`public_api_census.py --check`: 2,983 match;\n`check-changelog-release-ready.py`: ok;\n`check-tla-config-consistency.py`: ok\n\n**Risks.** The issue is only partly done: the early-release and hot-join\nopen-request stagings need a new test-only capability (#1142). The row\nis pinned to one deterministic window (steps 178–182). A later change to\ndisconnect timing, drop latency or prediction stalls may move it. The\nrow then fails loudly on its `relay_topology && round_fresh` premise,\nnot silently. Test and doc only; no production code changes.\n\n**Rollback.** Revert the squash commit. The #995 inert row is untouched.\n\n## Related Issues\n\nPart of #1016: the exact wedge only. #1142 holds the remainder with the\nprobe data. Narrowing #1016's acceptance, or keeping it open, is the\noperator's call; the request is on #1016. The item is removed from\n`PLAN.md` `Future` because the remainder is blocked on that decision.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T06:40:52Z",
          "tree_id": "2aca636ffa077916d56ef91e556ec059a2cbe032",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/2b2ce4832eedbbee26dfb4d35a465618fa90bb3d"
        },
        "date": 1797749711261,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 70,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 97,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 196,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 240,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 389,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 114,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 155,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 203,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 273,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 355,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 508,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 289,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 318,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 479,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 594,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 619,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 879,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 637,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 634,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 296,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32834,
            "range": "± 274",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 152603,
            "range": "± 961",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27271,
            "range": "± 69",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24920,
            "range": "± 81",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 140449,
            "range": "± 497",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 132119,
            "range": "± 695",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51360,
            "range": "± 155",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371284,
            "range": "± 829",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 244383,
            "range": "± 631",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1618201,
            "range": "± 63933",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49645,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51349,
            "range": "± 284",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91763,
            "range": "± 323",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 174628,
            "range": "± 518",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62221,
            "range": "± 359",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 215052,
            "range": "± 1511",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 238460,
            "range": "± 626",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 254248,
            "range": "± 813",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 441856,
            "range": "± 2319",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 815438,
            "range": "± 1823",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 296107,
            "range": "± 1689",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 981480,
            "range": "± 3631",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "291196754+bot-auto-commit[bot]@users.noreply.github.com",
            "name": "bot-auto-commit[bot]",
            "username": "bot-auto-commit[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "e661878e24df0567e6e348ebea3e92f97bb4d9bb",
          "message": "Prepare v0.16.0 release (#1144)\n\nAutomated preparation for Fortress Rollback v0.16.0.\n\nCloses #227\n\nThe weekly release workflow waits for CI, merges this PR, and dispatches\npublication.\n\nCo-authored-by: github-actions[bot] <github-actions[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-20T09:29:58Z",
          "tree_id": "f4f2c5ee166c02a400f2da19d62fb6d293e72962",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/e661878e24df0567e6e348ebea3e92f97bb4d9bb"
        },
        "date": 1797759819570,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 28,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 28,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 29,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 26,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 41,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 120,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 37,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 56,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 211,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 154,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 234,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 380,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 103,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 194,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 272,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 270,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 367,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 514,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 248,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 324,
            "range": "± 37",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 462,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 602,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 377,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 593,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 898,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 51,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 664,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 638,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 289,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32670,
            "range": "± 296",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 150366,
            "range": "± 807",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26797,
            "range": "± 154",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24592,
            "range": "± 95",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137677,
            "range": "± 2517",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 129892,
            "range": "± 1985",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50684,
            "range": "± 175",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 369572,
            "range": "± 3809",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241840,
            "range": "± 2124",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1530270,
            "range": "± 36251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49226,
            "range": "± 343",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51388,
            "range": "± 314",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 90762,
            "range": "± 391",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 171636,
            "range": "± 637",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 61723,
            "range": "± 329",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 212322,
            "range": "± 727",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 235290,
            "range": "± 951",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 249979,
            "range": "± 593",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 432014,
            "range": "± 4292",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 805285,
            "range": "± 5039",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 293358,
            "range": "± 8504",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 968530,
            "range": "± 5244",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "985d1d63b54896e00691bfe8cd6de95b76c1f11e",
          "message": "fix(sessions): a drop awaits a participant still synchronizing (#1128) (#1146)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** #1128 asked whether any path puts a connected participant's\nendpoint in `Synchronizing` while a coordinated-drop attempt is open.\n`coordinated_drop_participant_unresponsive` excuses such a participant\nfrom a bare-quorum Report or Ready. One such path exists, and it wedges\nthe mesh. This PR adds the red tests and the fix.\n\n**Path.** `remove_player` is admitted during initial synchronization,\nand the membership epoch (`coordinated_drop_membership_epoch`) has no\n`Running` filter. In the staging, the link between the coordinator (peer\n0) and the last peer is blocked both ways, and every other link is up.\nPeer 0 and the last peer stay `Synchronizing` with each other, and the\nrest are `Running`. Peer 0 then calls `remove_player(1)`. Two checks\ntreated \"not `Running`\" as gone:\n\n- **Witness excusal** (`coordinated_drop_participant_unresponsive`):\nwith five players, the participants are {0, 2, 3, 4} and the quorum is\n3. Peer 0 excused peer 4 and committed with peers 2 and 3 at step 2.\nPeer 4 held no certificate. Once its link synced, it failed closed: \"a\npeer's gossip reports player 1 disconnected with no committed drop\ncertificate\". Peers 0, 2 and 3 then sat at frame 8 with confirmed frame\n−1 for the rest of the run, waiting for peer 4's inputs.\n- **ParticipantLost** (in `drive_coordinated_drop`): with four players,\nthe participants are {0, 2, 3} and the quorum is all three. Peer 3\ncounted as lost, so peer 0 failed the removal closed at once.\n\n| Five players, link blocked 3 s (past the 2 s deadline) | before |\nafter |\n| --- | --- | --- |\n| `PeerDropped(1)` at peers 0, 2, 3 | step 2 | step 24 |\n| `PeerDropped(1)` at peer 4 | never | step 24 |\n| peer 4 after the heal | failed closed, `Synchronizing` | `Running` |\n| survivors after 120 more frames | frame 8, confirmed −1 | frame 120,\nconfirmed 118 |\n\nThe excusal is consistent only for a participant that is itself leaving:\npruned, stopped, or past a disconnect verdict (a silence timeout or a\ngoodbye). A synchronizing participant stays a member whose inputs every\nsurvivor needs.\n\n**Fix.** Both checks now treat a participant as gone only once its\nendpoint has stopped (`has_stopped()`: `Disconnected` or `Shutdown`).\nThe #1125 re-queue guard already uses that test. A participant still\ninitializing or synchronizing is awaited. In both stagings, its Report\nand Ready reach the coordinator through the other survivors' relays\nbefore the link heals. If nothing reaches the coordinator, the attempt\nfails closed at its 2 s operation deadline, because\n`coordinated_drop_deadline` does not extend for a participant that is\nnot running.\n\nDonor selection keeps the old test in a separate predicate,\n`coordinated_drop_donor_unreachable`, because a link that is not running\ncannot carry backfill chunks yet. Its behavior is unchanged at both call\nsites, in `drive_coordinated_drop` and in\n`coordinated_drop_accept_backfill`.\n\n`automatic_drop_survivor_quorum_met` is deliberately unchanged. It is\nthe documented partition gate for automatic timeouts and counts only\n`Running`, not-timed-out endpoints as reachable. That is more\nconservative, not a split-view risk.\n\nClassification: product bug, a liveness wedge plus a membership split\nview in a supported configuration. Approved as P3 in `PLAN.md` (#903).\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR. `coordinated-barrier` now maps\n`coordinated_drop_participant_unresponsive`,\n`coordinated_drop_donor_unreachable`,\n`coordinated_drop_remote_endpoint_is` and the three new tests.\n`model-impact.py affected --base origin/main` reports \"verification\nupdate: present\", and `check` is OK (12 components, 118 symbols, 127\nartifacts). `CoordinatedPeerDrop.tla` models two fixed survivors and no\nexcusal, and its scope leaves that composition to Rust tests, so the\nspec is unchanged.\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: both integration rows are red on `origin/main`, and two hand\nmutants fail the unit test (see Testing)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::peer_drop::p2p_remove_player_certifies_a_participant_still_synchronizing_with_the_coordinator`\n(five players) and\n`sessions::peer_drop::p2p_remove_player_does_not_count_a_synchronizing_participant_as_lost`\n(four players) share one helper. It runs the staging above with\n`TestClock` over a filtered channel mesh, asserting the staging first.\nThe link stays blocked for 60 polls, past the 2 s operation deadline, so\nthe certificate cannot depend on the heal. The test then asserts:\n  - one `PeerDropped(1)` at each survivor;\n  - every survivor `Running` after the heal;\n  - confirmed frames ≥ 100 after 120 frames;\n  - no `DesyncDetected` and no `NetworkProtocol` violation.\n\n**Red on `origin/main`:** the five-player row fails with `survivor 4\nmust commit the one certificate while the link is still blocked` and the\nfour-player row with `survivor 0 …`, both `left: [] right:\n[PlayerHandle(1)]`. With only the ParticipantLost hunk reverted, the\nfour-player row still fails at survivor 0.\n-\n`sessions::p2p_session::tests::synchronizing_participant_is_awaited_but_skipped_as_a_donor`:\na table over Running, Synchronizing, Running-after-goodbye and Stopped\nendpoints. It checks witness excusal, the missing-Ready excusal and\ndonor reachability, plus the local and unregistered handle arms. Two\nhand mutants are both killed: the excusal back to `!is_running()`, and\nthe donor predicate switched to `has_stopped()`.\n\n**Validation (f4a844de, local devcontainer):**\n\n- `cargo tf`: 3,262 passed. `cargo tfull` (tokio,json): 4,155 passed, 78\nskipped. `cargo nextest run --features hot-join`: 4,105 passed, 78\nskipped.\n- `cargo test --doc`: 160 passed. `RUSTDOCFLAGS=\"-D warnings\" cargo doc\n--no-deps --features hot-join,tokio,json,sync-send\n--document-private-items`: clean.\n- `cargo clippy --workspace --all-targets -- -D warnings` (no features)\nand `cargo c`: clean. `cargo check --target wasm32-unknown-unknown\n--lib`: clean.\n- **Nightly simulation lane** (not run by PR CI), seed base 50579325281,\nfresh census dir: the full workflow filter (8 seed shards plus 5\ntargeted probes, including\n`nightly_ci_2026_12_synchronizing_requester_seed_holds_invariants`)\npasses 13/13 in 278 s, and `merge_nightly_sometimes_state_census`\npasses.\n- `pytest scripts/tests`: 3,535 passed, 2 skipped. `public_api_census.py\n--check`: matches (2,983). `check-changelog-release-ready.py`: 1 entry,\nmax 267 characters. `agent-preflight.py --full --auto-fix`: 34 PASS, no\nchanges.\n\na8e499f2 only retires #1128 from `PLAN.md` (`check-plan-hygiene.py`\npasses); the code and tests are as validated at f4a844de, where the\nfirst CI round passed 44/44.\n\n**Cross-platform:** this touches session membership (the\nsessions/hot-join gate). The change swaps one endpoint-state predicate\nand has no float, width or time dependence. The wasm32 check ran\nlocally. The Godot and wasm-browser lanes run in this PR's CI and the\nmerge queue.\n\n## Risks\n\n- **Availability:** a participant whose link never synchronizes is no\nlonger excused or counted as lost. A coordinated drop during initial\nsynchronization that cannot reach it, directly or through relays, now\nfails closed at the 2 s deadline. Before, the drop committed without it:\nthat participant failed closed later while the survivors waited on it\nforever. With four players, it failed closed at once.\n- **CAP/PACELC:** membership/confirmation (PC/EC). The posture is\nunchanged: the quorum is the same, fewer participants can be excused,\nand ParticipantLost is only an early abort.\n- **Not pinned by a test:** switching the donor call sites back to the\nexcusal predicate. Their behavior is unchanged here.\n\n## Rollback\n\nRevert the squash commit. The production change is the two predicates in\n`coordinated_drop.rs`, plus a split-out donor predicate with the old\nsemantics. No wire, API or config change is involved.\n\n## Review\n\nA fresh-context reviewer read the diff and the explain-back without\nbuilding; it took two rounds and found nothing Critical or Major. In\nround 1 they confirmed:\n\n- the new excusal is a strict subset of the old one under the same\nquorum, so it cannot certify anything the old code would not;\n- the hot-join paths cannot un-reserve a slot whose endpoint is not\nrunning, except the defensive reopen, where waiting is bounded;\n- the deadline does not extend for a non-running participant.\n\nTheir Minors are addressed in f4a844de:\n\n- the ParticipantLost gap, fixed here with the four-player row;\n- the failure-mechanism wording (\"held no certificate\", which matches\nthe violation the red run logged);\n- the predicate test's missing arms;\n- the goodbye verdict and the donor fallback in the docs;\n- the manifest mapping of the new helpers.\n\nRound 2 checked that delta. The ParticipantLost change is bounded by the\nbase deadline, and the 3-player test\n`p2p_continue_without_drop_during_synchronizing_fails_closed` now fails\nclosed on Timeout instead of ParticipantLost, as its comment allows. Two\nMinors are left as is: the donor call-site swap is not pinned, and the\nintegration test counts protocol warnings as failures on purpose, for a\nclean scenario.\n\n## Related Issues\n\nFixes #1128.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T19:00:53Z",
          "tree_id": "3f279585c8b48ee243a336771f4b272091ea23a9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/985d1d63b54896e00691bfe8cd6de95b76c1f11e"
        },
        "date": 1797794204812,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 116,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 95,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 196,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 241,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 394,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 127,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 276,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 360,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 510,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 319,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 469,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 579,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 368,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 577,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 849,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 601,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 600,
            "range": "± 46",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32533,
            "range": "± 118",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 150142,
            "range": "± 322",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26994,
            "range": "± 92",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24921,
            "range": "± 143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 140210,
            "range": "± 675",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 130816,
            "range": "± 407",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50717,
            "range": "± 181",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 368707,
            "range": "± 621",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 242654,
            "range": "± 820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1587924,
            "range": "± 38284",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 48771,
            "range": "± 454",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51075,
            "range": "± 227",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 89884,
            "range": "± 516",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 171795,
            "range": "± 970",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 61332,
            "range": "± 1454",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 210700,
            "range": "± 1482",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 235877,
            "range": "± 651",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 251266,
            "range": "± 4722",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 432900,
            "range": "± 2100",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 798960,
            "range": "± 4935",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 290108,
            "range": "± 1344",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 958839,
            "range": "± 4548",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "74219413f89c553afad7efe0197edd78c835c386",
          "message": "fix(spectator): drop a failover host that runs a ring past an unresolved frame (#1147) (#1150)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Fix #1147 (P1). A failover spectator wedged for good after one\nhost link failed. It now either keeps following, or ends its stream\nvisibly.\n\n**Bug.** A multi-host spectator keeps its highest-priority connected\nhost canonical. While that primary is silent but not yet timed out, the\nspectator commits nothing, yet lower-priority hosts keep forwarding.\nEach host's staging ring holds `buffer_size` frames. A newer frame\noverwrote an *unresolved* frame in the same slot, and the protocol had\nalready acked that frame, so the host never re-sent it. After the\nprimary timed out, the promoted host's slot for `last_recv_frame + 1`\nheld a later frame, so `advance_frame` returned `PredictionThreshold`\nforever with no event or error. Defaults are enough to trigger it: 60\nframes of buffer against a 2 s timeout, which is about 120 frames at 60\nFPS, when only the primary's link to the spectator fails while the game\nkeeps running.\n\n**Fix.** `handle_host_input` (`convergence.rs`) no longer stages over an\nunresolved frame. Instead it reports a `FrameSync` warning and returns\n`false`, and the caller drops the host with a `Disconnected` event, as\n#1121 does for an acked input the spectator cannot stage. Such a host\ncan't be followed anyway. It is more than `buffer_size` frames past\n`last_recv_frame`, and the spectator's playback is at most\n`last_recv_frame + 1`, so once promoted its frames would overwrite\ninputs not yet played (`SpectatorTooFarBehind`). There is no protocol or\nwire change. With the default buffer, the red scenario now ends in\n`SpectatorStreamEnded` once the primary times out. With a buffer that\ncovers the lag, the spectator keeps following the promoted host.\n\n**Design considered and backed out.** I first tried a protocol receive\nceiling: the spectator withholds acks above `last_recv_frame +\nbuffer_size`, so the host re-sends. It made held-back hosts resend up to\n`pending_output_limit` frames in every packet, which tripped the\nError-severity IPv4 fragmentation alarm, and the promoted host still\nended in `SpectatorTooFarBehind`. See #1147 comment 7893671184.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none`: no mapped production path or symbol changed (`python3\nscripts/verification/model-impact.py affected --base origin/main`: \"No\nmapped verification impact\")\n- [ ] `updated: <spec/proof>`: the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>`: a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`sessions::spectator::multi_host_spectator_after_a_primary_link_fails_mid_game_never_wedges`:\ntwo hosts and a multi-host spectator on `FilterSocket`s with default\nconfigs, a `TestClock` advanced 16 ms per frame, and `addr1 -> addr3`\nblocked at step 30 while the hosts keep running.\n- Default buffer row: the spectator reports `Disconnected` for the\nsecondary, then for the primary, and ends with `SpectatorStreamEnded`.\n**Red on `main`:** `error None, spectator at Frame(28), primary removed\nat Some(Frame(28)), host2 at Frame(355)`.\n- `buffer_size: 256` row: only the primary leaves, and the spectator\nplays more than 50 frames past host2's frame at the failover. That frame\nbounds anything buffered by then; this run goes from 156 to 228. This is\nthe control, and it passes on `main` too. The frontier assertion was\ntightened in f47936e6 after CodeRabbit's review.\n-\n`sessions::p2p_spectator_session::tests::spectator_drops_a_secondary_host_that_runs_a_ring_past_an_unresolved_frame`:\na 4-slot ring. A full ring from the secondary is kept and commits once\nthat host is promoted. A slot holding the last resolved frame is reused.\nTwo overrunning frames (four input events) drop the host with one\n`Disconnected` event and exactly one `FrameSync` warning. **Red on\n`main`:** `the host past the ring is dropped: left 2, right 1`. Hand\nmutants are killed: `>` → `>=`, the unresolved filter → `true`, and\nalways reporting (`one report per dropped host: left 4, right 1`).\n-\n`sessions::p2p_spectator_session::tests::spectator_keeps_hosts_that_overrun_after_a_divergence_latch`:\nafter `SpectatorDivergence` nothing commits again, so no host is dropped\n(and no misleading `Disconnected` is emitted) for running past the\nfrozen frontier. Hand mutant killed: dropping the latch check gives\n`left: 1, right: 2`.\n-\n`simulation::fleet::spectator_failover_survives_configured_host_kill_under_partition`:\nthe partition-only control now expects `spectator_final_hosts ==\nSome(1)` instead of `Some(3)`. In that control the stale host 0 stays\nconnected and canonical while the majority's hosts run about 700 frames\npast it. On `main` those hosts stayed connected only because their\nunresolved, acked frames had already been overwritten, so promoting\neither one would have wedged. Every other assertion in the test is\nunchanged and passes, including the killed variant: failover, 2 hosts\nkept, the spectator still displaying.\n- `scripts/simulation/violation-site-baseline.tsv`: +1 site, from 333 to\n334.\n\n**Validation (local devcontainer, 8 cores):**\n\n- `cargo tfull`: 4,158 passed, 78 skipped. `cargo nextest run --features\nhot-join`: 4,108 passed, 78 skipped. `cargo test --doc`: 160 passed.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items`: clean. `cargo\nclippy --workspace --all-targets -- -D warnings` with no features, and\n`cargo c`: clean. `cargo check --target wasm32-unknown-unknown --lib`:\nclean.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: 34 PASS, no\nchanges. `pytest scripts/tests`: 3,535 passed, 2 skipped (after the\nbaseline update). `public_api_census.py --check`: matches (2,983).\n`check-changelog-release-ready.py`: max entry 267 characters.\n- **Nightly lane, locally (release, `--features hot-join`):** the full\nCI `-E` filter (8 seed shards plus 5 targeted probes) passed 13/13 at\nseed bases 20261220 (232 s), 31337 (292 s) and 50579325281 (228 s, the\nlatest scheduled run), and `merge_nightly_sometimes_state_census`\npasses. These runs used the 5bf4e727 source. The review-round commit\n4e64c3c3 changes only what happens after a divergence latch and how many\ntimes an overrun is reported. The same two fresh bases also passed 8/8\nshards on `main` before the change.\n\n**Cross-platform:** this touches spectator membership (the sessions\ngate). The change is one `Frame` comparison and an existing drop path,\nwith no float, width or time dependence. The wasm32 check ran locally.\nThe wasm-browser and Godot lanes run in this PR's CI and the merge\nqueue.\n\n## Risks\n\n- A failover spectator now drops a lower-priority host that runs more\nthan `buffer_size` frames past the last resolved frame. Before, that\nhost stayed connected with corrupted staging. If the canonical host\nlater recovers, the spectator continues without that redundancy. If it\ndies instead, the stream ends (`SpectatorStreamEnded`) where it used to\nwedge. The guide and the `buffer_size` rustdoc say to size the buffer\nfor the frames played during `disconnect_timeout`.\n- CAP/PACELC: spectator presentation (PA/EL). No mesh membership or\nconfirmation logic changes.\n- Not covered here: letting a spectator that is more than a buffer\nbehind catch up instead of reporting `SpectatorTooFarBehind` would need\nplayback-aware backpressure, which changes behaviour for every slow\nspectator. That is recorded on #1147 for an operator decision.\n\n## Rollback\n\nRevert the squash commit. The production change is the drop branch in\n`handle_host_input` plus doc text. No wire, API or config change is\ninvolved.\n\n## Review\n\nA fresh-context reviewer read the diff and the explain-back, without\nbuilding, and found nothing Critical or Major. They confirmed that the\ndrop cannot fire for a host that is behind, a duplicate frame, a NULL\n`last_recv_frame`, a slot holding the last resolved frame, or the\n`seek_to_frame`/rewind and hot-join paths. They also confirmed the\n\"cannot be followed\" claim: a commit burst does not wait for playback,\nso one of more than `buffer_size` frames overwrites unplayed slots,\nwhich leads to `SpectatorTooFarBehind`. Finally, they confirmed the\n`Some(3)` → `Some(1)` change as a legitimate consequence. Their Minors\nare addressed in 4e64c3c3:\n- no drop after a divergence latch, with a new test;\n- one report per dropped host, with an asserted count;\n- a sizing margin in the docs (frames played during the timeout plus\n`stream_delay`; the example uses 180);\n- the `PLAN.md` text.\n\nThey also flagged other simulation tests that assume every host is\nretained (`differential.rs`, `census.rs`). The whole simulation suite\nruns in `cargo tfull` and the `hot-join` run above, and it passes.\n\n## Related Issues\n\nFixes #1147. Found in the manual membership lens pass, digest #1149,\nwhich also filed #1148.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T21:00:07Z",
          "tree_id": "7c3dae1c6cc6eccdd0fbbd442b1251998af6c70c",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/74219413f89c553afad7efe0197edd78c835c386"
        },
        "date": 1797801256288,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 105,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 149,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 77,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 102,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 95,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 205,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 284,
            "range": "± 79",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 333,
            "range": "± 84",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 462,
            "range": "± 87",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 90,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 136,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 163,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 204,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 278,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 346,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 403,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 550,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 330,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 493,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 646,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 136,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 572,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 943,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1404,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 710,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 693,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 349,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 38842,
            "range": "± 128",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 176738,
            "range": "± 610",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 32369,
            "range": "± 116",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 29843,
            "range": "± 193",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 163799,
            "range": "± 778",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 152769,
            "range": "± 816",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 61214,
            "range": "± 344",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 253612,
            "range": "± 1045",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 280499,
            "range": "± 1533",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1131448,
            "range": "± 16021",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 58910,
            "range": "± 286",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 62087,
            "range": "± 173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 110809,
            "range": "± 600",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 209246,
            "range": "± 971",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 74499,
            "range": "± 273",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 251370,
            "range": "± 1046",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 282529,
            "range": "± 1091",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 303038,
            "range": "± 1103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 528402,
            "range": "± 2512",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1000045,
            "range": "± 2911",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 353082,
            "range": "± 900",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1202013,
            "range": "± 3583",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "184dc4d3043eb1268e8b8a62653425fbb45dd708",
          "message": "chore(crate): ship inline test and proof modules out of the crates.io archive (#593) (#1152)\n\n## Description\n\n**Goal (#593 item 2, crate size):** the crates.io archive already leaves\nout `tests.rs`, `*_tests.rs` and `kani_*.rs` files (#871). But 58 inline\n`#[cfg(test)]`/`#[cfg(kani)]` modules still sat inside packaged sources,\nmaking up 651,692 of the 3,441,342 shipped `.rs` bytes. This PR moves\neach one into the child file its name already selects (`src/rle.rs` `mod\ntests { .. }` → `src/rle/tests.rs`). Module paths, attributes and\ncontents are unchanged.\n\n| `cargo package` (75 files both) | uncompressed | `.crate` bytes |\n| --- | --- | --- |\n| `main` 74219413 | 3.4 MiB | 812,699 |\n| this PR | 2.7 MiB | 697,373 (**−14.2%**) |\n\nTwo problems with the same root cause (test code leaving its inline\n`#[cfg(test)]` wrapper) are fixed here as well:\n\n1. **Orphaned proptest seeds (pre-existing).** proptest finds regression\nseeds by the test's `file!()`: `src/<rel>.rs` reads\n`proptest-regressions/<rel>.txt`. Two committed seed files stopped\nmatching when earlier moves relocated their tests, so proptest never\nreplayed them. `input_queue.txt` names `src/input_queue.rs`, which no\nlonger exists, and `network/codec.txt` names `codec.rs`, which runs no\nproptest. They now live where proptest reads them, `rle.txt`/`rng.txt`\nfollow their property tests, and a new Script Tests guard fails whenever\na seed file maps to a missing or proptest-free source.\n2. **Scanners read gated child files as production.**\n`check-unbounded-alloc.py` and `violation_sites.py` excluded only inline\n`#[cfg(test)]` spans. A file behind `#[cfg(test)] mod tests;` has no cfg\nof its own, so the alloc hook demanded `// alloc-bound:` markers in test\ncode (19 after this move). The violation-site inventory also recorded\ntest-only call locations, so coverage of a test line could count a\nproduction site as exercised; one such location already existed on\n`main`. Both now share one resolver,\n`violation_sites.is_test_only_module_file`. It skips a file only when\nevery column-0 `mod name;` declaration in its parent carries a cfg that\n**requires** test, kani or loom; children of such a file are skipped\ntoo. `cfg(not(test))`, `cfg(any(test, ..))`, `cfg_attr(test, ..)`,\n`#[path]` declarations, string literals and inline-module declarations\nnever skip a file.\n3. **Kani cost advisory went blind.** `check-kani-violation-cost.sh`\nscanned only files containing `kani::proof`, which are now only proof\nfiles. It now also scans the file declaring each proof module. That\nrestores `main`'s 8 findings, plus 19 that earlier moves had already\nhidden in `input_queue/mod.rs` and `protocol/mod.rs`.\n\nNo CHANGELOG entry: consumers compile identical code, and policy\nexcludes internal refactoring. **For the operator:** #871 recorded its\ndownload-size drop under `### Changed`; doing that here would raise the\nnext release's floor from patch to minor. Say if you want the line\nanyway.\n\n## Type of Change\n\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main`: \"No mapped verification\nimpact\")\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness — n/a: Kani proofs moved verbatim; `--cfg kani` expansion is\nidentical.\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (also no-feature `-D warnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly — n/a\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes —\ndeliberately not (see above)\n- [ ] I have updated relevant examples in the `examples/` directory —\nn/a\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Evidence that the move changes no behavior:**\n\n- `-Zunpretty=expanded` (nightly-2026-08-26) of the lib test target with\ndefault features and with `tokio,json,hot-join,sync-send`, and of `--cfg\nkani`: whitespace-free token streams are **identical** once the embedded\nlocations (`file!()`/`line!()`/`column!()` in `prop_assert!`, violation\nmacros and `#[test]` descriptors) are normalized. The Kani expansion is\nidentical even without normalizing.\n- `cargo nextest list --workspace --all-targets`: identical before/after\nfor both feature sets.\n- `cargo tfull`: 4,158 passed, 78 skipped. `cargo test --doc --features\ntokio,json,hot-join,sync-send`: 171 passed. rustdoc `-D warnings\n--document-private-items`: clean.\n- Public API census: unchanged (2,983 symbols). Kani coverage: 143\nproofs registered. `violation_sites.py --check`: 334 sites unchanged.\n- `python3 -m pytest -q scripts/tests`: 3,638 passed, 2 skipped.\n`agent-preflight.py --full --auto-fix`: all 33 checks pass. `cargo\npackage` (with verify) builds from the 75 shipped files. `cargo mutants\n--list`: identical 6,518 mutants before and after (none in moved files;\n23 pre-existing hot-join fixture mutants filed as #1151).\n\n**Red → green:**\n\n- `test_proptest_regressions.py` on an `origin/main` worktree fails for\nexactly `input_queue.txt` and `network/codec.txt` (2 failed, 4 passed);\n6 pass here. `strace` of the lib test binary shows both repaired files\nopened (fd 3, 4).\n- New `test_check_unbounded_alloc.py` cases against the old hook: 6\nfail, plus the 2 real-tree checks once the files move; 96 pass with the\nfix.\n- New `test_violation_sites.py` cases against the old scanner: 6 fail;\nall pass with the fix. Locations in test files: 1 on `main` → 0.\n\n- Review round (fresh-context reviewer + CodeRabbit): each added case\nfails against the commit before its fix. That is 7 strict-gate cases\nagainst ae4d3377, 4 `#[path]` cases against f9534ed2, and 4 cost-scan\ncases against the old script; the old proptest substring check accepts\nall 3 non-invocations in the new table.\n- Rounds 3–4 (operator sign-off in the PR comments): CodeRabbit's\nre-check found the literal-span fix incomplete (58a8f64d also fixes the\npre-existing `_attribute_ranges`). The OpenAI review found a `mod lib;`\nchild edge (38909e37), a nested `lib.rs` treated as a parent (cfff8b38,\nMajor) and a weak Display assertion (84e0123d; a hand mutant passes the\nold check). Each new case fails against the commit before its fix.\n- Final head: `pytest -q scripts/tests` 3,675 passed, 2 skipped; `cargo\ntf` 3,265 passed; `agent-preflight.py --full --auto-fix` passes; both\nclippy profiles clean; model-impact none; census 2,983.\n\n**Tests added/modified:** `scripts/tests/test_proptest_regressions.py`\n(new), `scripts/tests/test_check_kani_violation_cost.py` (new),\n`scripts/tests/test_check_unbounded_alloc.py`,\n`scripts/tests/test_violation_sites.py`.\n\n## Risks and rollback\n\n- Risk: a later inline test module named outside the allowlist\n(`test_support`) still ships. One remains (954 bytes in\n`compression.rs`).\n- Risk: the shared resolver trusts rustfmt's column-0 placement of\nfile-level `mod` items; an unusual layout falls back to scanning (a\nfalse positive, never a hidden production file).\n- Residual: the proptest guard proves that a seed file's source runs *a*\nproptest, not the one that wrote the seed.\n- Rollback: revert the three commits; nothing outside `src/` test\nmodules, `proptest-regressions/` and `scripts/` changes.\n\n## Related Issues\n\nRelates to #593 (item 2; approval: the operator's session prompt targets\ncrate size). Claim:\nhttps://github.com/Ambiguous-Interactive/fortress-rollback/issues/593#issuecomment-7894707765\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T22:40:44Z",
          "tree_id": "750887e465b97abe11288b9f285e9f5747e7509a",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/184dc4d3043eb1268e8b8a62653425fbb45dd708"
        },
        "date": 1797807256125,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 112,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 67,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 203,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 258,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 378,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 97,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 112,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 209,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 267,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 400,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 496,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 241,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 324,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 457,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 607,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 364,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 580,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 842,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 36,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 607,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 604,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32959,
            "range": "± 189",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 151412,
            "range": "± 3283",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27174,
            "range": "± 402",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25236,
            "range": "± 81",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 139527,
            "range": "± 877",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 131991,
            "range": "± 326",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51674,
            "range": "± 331",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371548,
            "range": "± 693",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 244170,
            "range": "± 1273",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1630169,
            "range": "± 80235",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49275,
            "range": "± 600",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 52356,
            "range": "± 337",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91087,
            "range": "± 594",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 171937,
            "range": "± 1143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62485,
            "range": "± 383",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 213044,
            "range": "± 1407",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 237379,
            "range": "± 1043",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 253651,
            "range": "± 1054",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 433930,
            "range": "± 3255",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 806117,
            "range": "± 4808",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 294783,
            "range": "± 8872",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 967179,
            "range": "± 7570",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "cfdb6dba0b358fc86184f15059b8a6186c1066f7",
          "message": "chore(crate): trim lifecycle.rs comments to their why (#593) (#1154)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nThe first item-1 slice of #593: \"Remove code comments until what we have\nis only necessary... never describe 'what'\". Comments are 66% of the\ncompressed crate: a gzip of the packaged files is 695,335 bytes on\n`main`, and 238,317 with every comment stripped. This PR trims the\ncomments in one internal module,\n`src/sessions/p2p_session/lifecycle.rs`. That file had 1,513 comment\nlines out of 3,210, and only one of its methods is public.\n\n- **Removed:** comments that restate the next line (`// advance the\nframe`, `// check if all remotes are synchronized now`), history\nnarration (\"Extracted from `p2p_session.rs`…\", \"observed pre-fix\") and\nreview-round labels (\"Round-5 Finding 1\", \"S34 R2 MINOR-B\", \"F11\").\n- **Tightened:** the remaining \"why\" comments keep their invariant and\ntheir issue reference in fewer words.\n- **Moved, not deleted:** nine long design arguments now live in the\nnew, unpackaged design note `docs/specs/confirmed-frame-fold.md`. They\nare the gossip-min bound and its soundness and liveness proofs, the\nrelay-topology gate, settling the floor round, the post-prune hold, the\npending-reactivation clamp, consuming a relay's round floor, pessimistic\nfloors, the cold-start gossip hold and the reactivation shield. The text\nis verbatim: intra-doc links became code spans and rustdoc headings\nbecame `###`. The code keeps a short summary that names each section.\nThe note is in the mkdocs nav and `docs/specs/README.md`.\n- **Kept:** the public `all_sync_health` rustdoc, the `alloc-bound:`\njustification, every `Unreachable by construction:` marker (cited by\n`scripts/simulation/violation_census.py`), and the issue references.\n- **Cross-references:** comments that pointed at the moved rustdoc now\nname the note: one in `hot_join.rs`, two in the public `confirmed_frame`\nrustdoc, which now link to the published page\n(https://ambiguous-interactive.github.io/fortress-rollback/specs/confirmed-frame-fold/)\nbecause the package does not ship the note, and nine in test files.\nSeveral of these already named a \"# Documented residuals\" section that\nno longer existed on `main`. The note is also listed in `llms.txt` and\n`docs/README.md`.\n\n| Measure | `main` 184dc4d3 | This PR |\n| --- | ---: | ---: |\n| `lifecycle.rs` bytes | 171,332 | 95,431 (−44%) |\n| Packaged `.rs` bytes | 2,794,682 | 2,718,773 (−75,909) |\n| Packaged code bytes (comments excluded) | 1,311,908 | 1,311,908 |\n| `.crate` (`cargo package --no-verify`) | 697,361 (681.0 KiB) | 672,630\n(656.9 KiB), −24,731 (−3.5%) |\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n(`model-impact.py affected --base origin/main`: \"No mapped verification\nimpact\"; comment-only edits are not impact, #821)\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no code changed)\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (comment-only; the differential below is the evidence)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(none: consumers compile identical code)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Comment-only evidence:**\n\n- The edit script refused any replaced line that was not a comment, any\nreplacement that was not a comment, and any change of comment kind\n(`///`, `//!`, `//`).\n- A lexer drops line, block and doc comments, is aware of strings, raw\nstrings and char literals, and collapses whitespace. It gives identical\ntoken streams for `main` and this branch in all six touched `.rs` files,\nincluding 44,149 characters for `lifecycle.rs`. As a control, changing\n`>= 2` to `>= 3` in the code reports a difference.\n\n**Validation:**\n\n- `cargo fmt --all -- --check`: clean.\n- `cargo clippy --workspace --all-targets -- -D warnings`: clean with no\nfeatures and with `tokio,json,hot-join,sync-send`.\n- `cargo tfull`: 4,158 passed, 78 skipped. With `--features\ntokio,json,hot-join`: 4,159 passed, 78 skipped.\n- `cargo test --doc --features tokio,json,hot-join,sync-send`: 171\npassed.\n- `RUSTDOCFLAGS=\"-D warnings\" cargo doc --no-deps --features\nhot-join,tokio,json,sync-send --document-private-items`: clean. The\nno-feature private-items build fails on four links in `codec.rs` and\n`messages.rs` that predate this PR and that it does not touch; filed as\n#1153.\n- `python3 scripts/ci/agent-preflight.py --full --auto-fix`: 33 checks\npass.\n- `python3 -m pytest -q scripts/tests`: 3,675 passed, 2 skipped.\n- `model-impact.py affected --base origin/main`: no mapped impact.\n`public_api_census.py --check`: 2,983 symbols, matches.\n`check-changelog-release-ready.py`: OK.\n- `check-links.py`: 0 errors. `check-doc-claims.py`, `typos`, and\nmarkdownlint 0.50 with the `rumdl.toml` rule set on the changed\nMarkdown: clean.\n- **Fresh-context review:** 2 Major, 10 Minor and 7 Nit findings, all\nfixed. The Majors were an MD032 list spacing error, and the\n`apply_settled_drop_cuts` equivalence argument, which had been dropped\nand is now restored. The reviewer checked all nine moved sections\nagainst `main` with a script and found them verbatim.\n\n## Risks and rollback\n\n- **Risk:** a shortened comment loses a nuance. The long arguments moved\nverbatim, and a fresh-context review checked every rewritten comment\nagainst its code. Report-site line numbers in `lifecycle.rs` shift;\nviolation-site IDs hash the message, not the line.\n- **Size:** 11 files, +1,132/−1,457 (net −325). Most of the added lines\nare the moved design note.\n- **Review round 1:** OpenAI found nothing. CodeRabbit found 1 Minor,\nthe checkout-only path in the public rustdoc, fixed in d8be2a5f.\n- **Rollback:** revert the commits. No behavior, API, wire or proof\nchange.\n\n## Related Issues\n\nRelates to #593 (item 1, first slice). Approval: the operator's session\nprompt (\"correctness, API simplicity, and reducing the crate size\");\nclaim in #593 comment 7896276991.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.5 <noreply@anthropic.com>",
          "timestamp": "2026-12-20T23:47:19Z",
          "tree_id": "c023f35603817420ff3901e2a0893d0b4c8e7829",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cfdb6dba0b358fc86184f15059b8a6186c1066f7"
        },
        "date": 1797811320691,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 202,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 290,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 350,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 536,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 155,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 186,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 258,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 306,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 395,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 583,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 783,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 328,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 447,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 661,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 811,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 152,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 436,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 714,
            "range": "± 46",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1023,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 743,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 750,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 44,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 113,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 44530,
            "range": "± 278",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 197312,
            "range": "± 941",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35893,
            "range": "± 126",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32931,
            "range": "± 113",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 181357,
            "range": "± 712",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 173007,
            "range": "± 696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 69868,
            "range": "± 352",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 457928,
            "range": "± 5143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 321887,
            "range": "± 5426",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1971381,
            "range": "± 68675",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 66562,
            "range": "± 468",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69977,
            "range": "± 336",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 122198,
            "range": "± 1616",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 231036,
            "range": "± 1174",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 85242,
            "range": "± 1003",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 288336,
            "range": "± 4176",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 312604,
            "range": "± 2004",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 322875,
            "range": "± 5519",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 556896,
            "range": "± 8826",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1028381,
            "range": "± 14845",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 384025,
            "range": "± 2313",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1227922,
            "range": "± 6037",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "f8e9ff6a1b449c83de2ef07b138ec93f264a8934",
          "message": "test(network): run the real-UDP tests again and keep the soak spectator alive (#1157) (#1158)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Fix #1157: make the nightly network lane green for the right\nreason, and make the real-UDP tests run again.\n\n**1. Every multi-process test was a silent no-op.** `find_peer_binary`\nassumed test executables sit one level below the profile directory. Rust\n1.100 moved them to `build/<package>/<hash>/out/`, so the lookup failed,\nand each test printed `SKIP` and passed. The per-PR lane reported 62\npasses in 0.2 s and the nightly lane 47 in 0.2 s, on every OS. The\nnightly run of 2026-11-12 (Rust 1.99.1) had no skips; the run of\n2026-11-28 (1.100.1) had 47.\n\n- The lookup now searches every directory above the test executable, so\nit does not depend on the layout.\n- When `FORTRESS_NETWORK_TIER` is set, a missing binary fails the test\ninstead of skipping it. `ci-network.yml` and the nightly lane already\nset it; `ci-rust.yml`, which also builds the binary, now does too. A\nlocal run without the variable still skips.\n\n**2. The soak has been red for three nights.** Bisect: 985d1d63 passes,\n74219413 (#1150) fails with `SpectatorStreamEnded { frame: 100001 }`.\nThe cause is the soak, not #1150. Before #1150 its spectator wedged\nsilently at the first hot join (frame 100000 for N=2, 100005 for N=4)\nand stayed there for the rest of the run, because the only check was\n`current_frame > 0`. #1150 made that wedge visible, as the user guide\ndocuments: the default 60-frame buffer does not cover the 125 frames\nplayed during the 2 s disconnect timeout.\n\n- The soak's spectator now has a 256-frame buffer and `catchup_speed:\n2`.\n- Every checkpoint asserts that the spectator is within 32 frames of the\nmesh's confirmed frame.\n- Each phase stages one spectator failover: every hot join replaces slot\n0, and the spectator does not re-add a removed host.\n\nNo production code changes.\n\n**Risks.** The per-PR lanes now spend real time on UDP tests (33 s\nlocally in release) and can surface real failures that were hidden. That\nis the intent.\n\n**Rollback.** Revert this commit; the lanes go back to skipping and the\nsoak goes back to red.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no production code\nchanged)\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [ ] I have updated the documentation accordingly (n/a)\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(n/a: tests and CI only)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`find_peer_binary_above_finds_the_profile_directory_in_every_cargo_layout`\nreplaces `test_find_peer_binary_when_exists`, which passed whether or\nnot the binary was found.\n- `peer_binary_is_required_exactly_when_a_tier_is_set`.\n- `four_million_frame_soak_preserves_bounds_replay_and_lifecycle`:\nspectator buffer and follow assertion.\n\n**Manual testing performed (Linux, cargo 1.100.0, release):**\n\n- Red: the soak on `main` fails at frame 100001. Green: passes in 144 s.\n- Control: this soak on 985d1d63 with the buffer set back to 60 fails\nthe new assertion (`at frame 100000 with 150000 confirmed`), where the\nold assertion passed.\n- Binary removed, `FORTRESS_NETWORK_TIER=smoke`: 20 tests fail with the\nbuild command. Without the variable: all pass by skipping.\n- Smoke tier with the binary: 63 passed in 33 s, 0 skips. Nightly tier:\n47 passed in 459 s, 0 skips.\n- `cargo tfull`: 4,159 passed. Doctests: 171 passed. Script tests: 3,675\npassed. `agent-preflight.py --full`: pass.\n- Nightly workflow dispatched on this branch: run 51399838778 (Ubuntu\nand Docker passed; macOS and Windows were still running when this was\nwritten).\n\n## Related Issues\n\nFixes #1157. Relates to #1147, #1150.\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T18:19:22Z",
          "tree_id": "ce7c59558c48319f70e194221176e73cdb66c736",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f8e9ff6a1b449c83de2ef07b138ec93f264a8934"
        },
        "date": 1798050824144,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 197,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 284,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 250,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 358,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 522,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 159,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 190,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 274,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 335,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 427,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 475,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 578,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 782,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 334,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 448,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 636,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 817,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 151,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 435,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 736,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1034,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 726,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 730,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 113,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42968,
            "range": "± 247",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191796,
            "range": "± 1168",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35666,
            "range": "± 193",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32718,
            "range": "± 150",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 179449,
            "range": "± 1237",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169815,
            "range": "± 477",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67428,
            "range": "± 1049",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 450221,
            "range": "± 4714",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 310601,
            "range": "± 2289",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1931569,
            "range": "± 53465",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64369,
            "range": "± 159",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 68474,
            "range": "± 232",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 120364,
            "range": "± 544",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 227939,
            "range": "± 1743",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83451,
            "range": "± 386",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 278149,
            "range": "± 2473",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 306326,
            "range": "± 1323",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 317344,
            "range": "± 1294",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 547147,
            "range": "± 4647",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1019453,
            "range": "± 13428",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 371076,
            "range": "± 1614",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1210449,
            "range": "± 11746",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "0ab41b161980334c4d8c570c6fa507f98cef1d32",
          "message": "chore(crate): trim p2p_session/hot_join.rs comments to their why (#593) (#1161)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Next slice of #593: shrink what we ship to crates.io and make\n`src/sessions/p2p_session/hot_join.rs` readable. Its comments had grown\nto 1,904 of 4,719 lines.\n\n- Comments are cut to the non-obvious \"why\" (616 lines remain). The file\ngoes from 245 KB to 160 KB.\n- The 22 longest design arguments (commit evidence, freeze convergence,\nactivation-window backfill, joiner teardown and others) move to a new\nnote, `docs/specs/hot-join-lifecycle.md`, which the crates.io archive\ndoes not include. The code keeps a summary and names the section. The\nnote has small edits where the old text pointed at \"the comment above\"\nor was inaccurate.\n- One comment in `p2p_session.rs` now points at the note instead of a\nrustdoc section that moved.\n\n**Package size** (`cargo package`): 672,677 to 645,126 bytes compressed\n(-27,551, -4.1%).\n\n**No code changes.** The token stream of both `.rs` files is identical\nto `main` with comments stripped, by two independently written lexers. A\ncontrol edit to one code token is reported as different.\n\nA fresh-context review compared the new comments with the code and found\neight minor inaccuracies, all fixed here. It also found an older\nvalidation gap, filed separately rather than fixed in a comment-only PR.\n\n**Risk.** A shortened comment could mislead. **Rollback.** Revert;\nnothing at run time depends on this.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no code changed)\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (n/a: comments only)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(n/a: no user-facing change)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- (None)\n\n**Manual testing performed:**\n\n- On the final tree: `cargo tfull` 4,159 passed; private-items rustdoc\nwith `-D warnings`; public API census unchanged; model impact none; link\nand doc-claim checks; full agent preflight.\n- On the first commit, before the comment corrections: nextest with\n`tokio,json,hot-join` 4,144 passed; doctests 171 passed; script tests\n3,675 passed, 2 skipped.\n\n## Related Issues\n\nRelates to #593\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T18:49:01Z",
          "tree_id": "d5f65b3f28d325645ce673ad427b4176fdecf737",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/0ab41b161980334c4d8c570c6fa507f98cef1d32"
        },
        "date": 1798052688927,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 109,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 97,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 123,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 188,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 226,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 368,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 100,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 191,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 256,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 364,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 509,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 229,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 315,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 468,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 588,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 90,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 369,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 597,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 847,
            "range": "± 33",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 630,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 641,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33190,
            "range": "± 820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 153748,
            "range": "± 788",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27398,
            "range": "± 118",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25361,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 140170,
            "range": "± 769",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 131588,
            "range": "± 348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51315,
            "range": "± 211",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371051,
            "range": "± 1134",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 244551,
            "range": "± 343",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1666921,
            "range": "± 70884",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49451,
            "range": "± 58",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 52131,
            "range": "± 204",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91694,
            "range": "± 339",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 174392,
            "range": "± 1961",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62649,
            "range": "± 330",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 216016,
            "range": "± 1387",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 239249,
            "range": "± 1403",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 260941,
            "range": "± 2752",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 437451,
            "range": "± 1896",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 824974,
            "range": "± 11375",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 297468,
            "range": "± 5655",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 975976,
            "range": "± 16760",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "0bc867e55323a4d9803597e238011b25b97fda06",
          "message": "refactor(builder): make with_spectator_config the one spectator setter (#1163) (#1164)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** The non-breaking part of #1163: leave one recommended way to\nconfigure a spectator.\n\n- `SessionBuilder::with_max_frames_behind` and `with_catchup_speed` are\ndeprecated in favour of `with_spectator_config`, which their docs\nalready preferred. Both return `Result` but can only return `Ok`. They\nkeep working.\n- Two private `SessionBuilder` fields that shadowed `SpectatorConfig`\nare gone. Only `Debug` read them, and its output is unchanged.\n- The user guide shows `with_spectator_config` only.\n\nThe `#[deprecated]` attributes carry no `since`, because the\nrepository's doc rules forbid naming an unpublished version.\n\n**Risk.** A downstream build that calls these setters and denies\nwarnings fails until it migrates. **Rollback.** Revert this commit;\nnothing has been released with it.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a: none used these setters)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `legacy_spectator_setters_match_spectator_config`: the setters and the\nconfig give the same builder, and `Debug` keeps its fields. It also\npasses on the old builder.\n- The two existing setter tests now allow the deprecation and no longer\ncheck the removed private fields; they still check `spectator_config`.\n\n**Manual testing performed:**\n\n- `cargo tfull` 4,160 passed; nextest with `tokio,json,hot-join` 4,145\npassed; doctests 171 passed; private-items rustdoc with `-D warnings`;\nfull agent preflight. An independent review found no problems.\n\n## Related Issues\n\nRelates to #1163\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T19:09:35Z",
          "tree_id": "eb8e6a58bce31fe37021faa5e168ea933280b95b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/0bc867e55323a4d9803597e238011b25b97fda06"
        },
        "date": 1798053825743,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 115,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 43,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 129,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 59,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 80,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 141,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 226,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 169,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 266,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 431,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 130,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 200,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 293,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 321,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 401,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 575,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 250,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 337,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 520,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 665,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 595,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 999,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1499,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 706,
            "range": "± 59",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 704,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 99,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 305,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36630,
            "range": "± 334",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 160236,
            "range": "± 2565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 30782,
            "range": "± 429",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 28179,
            "range": "± 273",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 149731,
            "range": "± 1908",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 138742,
            "range": "± 1559",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 57112,
            "range": "± 458",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 240087,
            "range": "± 3070",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 253971,
            "range": "± 6256",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1049745,
            "range": "± 22303",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 54980,
            "range": "± 898",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 57016,
            "range": "± 1639",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 104146,
            "range": "± 2592",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 193228,
            "range": "± 3530",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 70530,
            "range": "± 1952",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 233547,
            "range": "± 4881",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 242033,
            "range": "± 5513",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 259525,
            "range": "± 4444",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 475026,
            "range": "± 11942",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 905162,
            "range": "± 16926",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 317908,
            "range": "± 6996",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1077787,
            "range": "± 21791",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "c576a22f2a4c0d5c0c88a478c129f2b488ef23d2",
          "message": "refactor(api): remove duplicate builder methods and string error variants (#1163) (#1165)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Leave one public way to do each thing (#1163). The operator\napproved all of these removals on 2026-12-23, without a deprecation\nperiod.\n\n- `start_spectator_session` and `start_spectator_session_multi` return\n`Result` with the exact startup error. The `try_` names and the `Option`\nforms are gone.\n- Removed `with_max_frames_behind` and `with_catchup_speed` (use\n`with_spectator_config`) and `with_sparse_saving_mode` (use\n`with_save_mode`).\n- Removed the string-based `FortressError::{InvalidRequest,\nInvalidFrame, SerializationError, InternalError, SocketError}`. No\nlibrary code in 0.16.0 built them. The `Structured` variants keep their\nnames.\n- `SessionBuilder`'s `Debug` output no longer prints two spectator\nsettings twice.\n\nThe public API snapshot goes from 2,983 to 2,935 symbols.\n`docs/migration.md` has a table with the replacement for every removed\nitem.\n\n**Behaviour.** The start methods keep the bodies of the old `try_`\nmethods. Nothing changes at run time except the `Debug` output.\n\n**Risk.** Callers must update. **Rollback.** Revert; nothing has been\nreleased with it.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- Eight tests deleted: seven in `builder/tests.rs` and one in\n`tests/sessions/spectator.rs`. They covered only a removed setter, the\nold `Debug` fields, or an error mapped to `None`; the matching\nexact-error tests remain.\n- Large and zero catch-up values are now tested through\n`with_spectator_config`.\n- Other spectator tests check `Ok`/`Err` instead of `Some`/`None`.\n\n**Manual testing performed:**\n\n- First commit: `cargo tfull` 4,152 passed; doctests 171 passed;\nprivate-items rustdoc with `-D warnings`; API census.\n- Final commit (docs, comments and example text only after that):\nclippy, nextest with `tokio,json,hot-join` 4,137 passed, full agent\npreflight.\n- An independent review found no code defects; its documentation\nfindings are fixed here.\n\n## Related Issues\n\nCloses #1163\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T20:03:22Z",
          "tree_id": "ddc2389bcd7d0fd083481ecad146d7f72fd32964",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c576a22f2a4c0d5c0c88a478c129f2b488ef23d2"
        },
        "date": 1798057102839,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 38,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 18,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 19,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 42,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 80,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 102,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 149,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 136,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 181,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 285,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 81,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 88,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 107,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 129,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 158,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 199,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 250,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 329,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 386,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 181,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 260,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 354,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 457,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 75,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 97,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 441,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 734,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1108,
            "range": "± 60",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 460,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 450,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 74,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 262,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 25927,
            "range": "± 201",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 119677,
            "range": "± 7840",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 21589,
            "range": "± 165",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 19868,
            "range": "± 121",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 110663,
            "range": "± 676",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 103002,
            "range": "± 480",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 46315,
            "range": "± 2290",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 167191,
            "range": "± 787",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 191072,
            "range": "± 9787",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 751365,
            "range": "± 35787",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 39117,
            "range": "± 2521",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 41655,
            "range": "± 1039",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 74061,
            "range": "± 4997",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 139462,
            "range": "± 219",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 51978,
            "range": "± 3478",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 168139,
            "range": "± 2696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 182489,
            "range": "± 1110",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 196262,
            "range": "± 6219",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 359771,
            "range": "± 1656",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 693384,
            "range": "± 2485",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 238046,
            "range": "± 12364",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 817764,
            "range": "± 5214",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "ada126aed9ca24d4ea652aece85269b736f2e212",
          "message": "chore(crate): trim p2p_session.rs comments to their why (#593) (#1166)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Next slice of #593: shrink what we ship to crates.io and make\n`src/sessions/p2p_session.rs` readable. Comments made up 60% of it.\n\n- Comments are cut to the non-obvious \"why\". The file goes from 290 KB\nto 207 KB and loses about 1,280 lines.\n- Nine long hot-join arguments move to\n`docs/specs/hot-join-lifecycle.md`. The removal protocol moves from\n`remove_player`'s rustdoc to a new `docs/specs/coordinated-removal.md`.\nThe crates.io archive includes neither. The moved text has small edits\nwhere it pointed at \"below\" or was inaccurate.\n- **Public rustdoc is shorter** for `remove_player`,\n`disconnect_player`, `set_input_delay`, `confirmed_frame`,\n`advance_frame`, `violation_observer` and\n`peer_checksum_mismatch_count`. Each keeps what a caller needs.\n`set_input_delay` now also lists the `ConfigValueOutOfRange` error it\ncould already return, and no longer lists errors only a library bug can\ncause one by one.\n\n**Package size** (`cargo package`): 643,597 to 617,068 bytes compressed\n(-26,529, -4.1%).\n\n**No code changes.** With comments stripped, the token stream of\n`p2p_session.rs` is identical to `main` by two independently written\nlexers.\n\nA fresh-context review compared every hunk with the code. It found no\nmajor problem, seven minor inaccuracies and some nits, all fixed here.\nTwo of the inaccuracies were already in the old comments.\n\n**Risk.** A shortened comment could mislead. **Rollback.** Revert;\nnothing at run time depends on this.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no code changed)\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (n/a: comments only)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(n/a: documentation only)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- (None)\n\n**Manual testing performed:**\n\n- On the final tree: `cargo tfull` 4,152 passed; rustdoc with `-D\nwarnings`, both default and private-items with features; public API\ncensus unchanged (2,935 symbols); model impact none; full agent\npreflight.\n- On the first commit, before the comment corrections: clippy; nextest\nwith `tokio,json,hot-join` 4,137 passed; doctests 171 passed; script\ntests 3,675 passed, 2 skipped.\n\n## Related Issues\n\nRelates to #593\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T21:34:54Z",
          "tree_id": "999638b4201781b5bb83d59b2cffefa2c8e84436",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ada126aed9ca24d4ea652aece85269b736f2e212"
        },
        "date": 1798062673254,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 198,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 140,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 271,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 354,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 511,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 143,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 185,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 256,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 312,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 387,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 477,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 572,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 754,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 335,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 452,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 631,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 787,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 151,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 466,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 747,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1047,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 760,
            "range": "± 21",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 769,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 115,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 361,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43072,
            "range": "± 337",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 193985,
            "range": "± 6536",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35384,
            "range": "± 241",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32518,
            "range": "± 106",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 179510,
            "range": "± 1092",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169454,
            "range": "± 1066",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68524,
            "range": "± 1419",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 463350,
            "range": "± 2953",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 315024,
            "range": "± 1402",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1956605,
            "range": "± 56905",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 65086,
            "range": "± 248",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67048,
            "range": "± 348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121890,
            "range": "± 342",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 227939,
            "range": "± 1218",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83393,
            "range": "± 575",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 280980,
            "range": "± 1316",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 307693,
            "range": "± 4119",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 316595,
            "range": "± 2015",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 552947,
            "range": "± 4920",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1020722,
            "range": "± 4737",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 374686,
            "range": "± 1980",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1219216,
            "range": "± 10648",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "204e1691bd7e3375caeb727da2478b5da960c6ea",
          "message": "chore(crate): trim network/protocol/mod.rs comments to their why (#593) (#1168)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Next slice of #593: shrink what we ship to crates.io and make\n`src/network/protocol/mod.rs` readable. Comments made up 49% of it.\n\n- Comments are cut to the non-obvious \"why\". The file goes from 170 KB\nto 122 KB.\n- Six long arguments move to `docs/specs/hot-join-lifecycle.md` and\n`docs/specs/confirmed-frame-fold.md`. The invariant lists for the\nproperty tests and Kani proofs move into those test modules. The\ncrates.io archive includes none of these files.\n- **Old comments that were wrong are corrected**, after checking them\nagainst the code. For example, `clear_pending_output` now says it is\nsafe only while the peer has acknowledged nothing, and the outstanding\nsync-request bound no longer claims that it prunes the stalest ID.\n\n**Package size** (`cargo package`): 617,079 to 601,144 bytes compressed\n(-15,935, -2.6%).\n\n**No code changes.** With comments stripped, the token streams of all\nfour touched `.rs` files are identical to `main`. Two deliberate code\nchanges to `mod.rs` were both detected by the same comparison.\n\nA fresh-context review compared every hunk with the code. It found no\nmajor problem, 12 minor ones and some nits, and the comments are fixed\nhere. One of them also raised a question about the code, filed as #1167.\n\n**Risk.** A shortened comment could mislead. **Rollback.** Revert;\nnothing at run time depends on this.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no code changed)\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (n/a: comments only)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(n/a: documentation only)\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- (None; two test modules gained header comments)\n\n**Manual testing performed, on the final tree:**\n\n- `cargo tfull` 4,152 passed; nextest with `tokio,json,hot-join` 4,137\npassed; default-feature doctests 160 passed; script tests 3,675 passed,\n2 skipped.\n- Clippy with and without features; rustdoc with `-D warnings`, default\nand private-items with features; public API census unchanged (2,935\nsymbols); model impact none; doc-claims, link and changelog checks; full\nagent preflight.\n\n## Related Issues\n\nRelates to #593. Filed #1167.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T22:14:06Z",
          "tree_id": "7162c7dd48c91b0f0459ffa88b412c7c3712df43",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/204e1691bd7e3375caeb727da2478b5da960c6ea"
        },
        "date": 1798064896833,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 36,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 66,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 197,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 28,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 96,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 139,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 200,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 284,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 354,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 511,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 168,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 177,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 208,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 312,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 418,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 477,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 594,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 754,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 319,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 437,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 618,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 788,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 151,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 467,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 754,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1058,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 44,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 743,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 748,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 45,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 115,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 361,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42857,
            "range": "± 214",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190843,
            "range": "± 5509",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35180,
            "range": "± 165",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32686,
            "range": "± 174",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 178287,
            "range": "± 984",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 168281,
            "range": "± 692",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68266,
            "range": "± 257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 453594,
            "range": "± 3280",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 315922,
            "range": "± 938",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1936268,
            "range": "± 54024",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 65789,
            "range": "± 1523",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 68330,
            "range": "± 477",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 122189,
            "range": "± 4909",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 228001,
            "range": "± 977",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83592,
            "range": "± 296",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 280524,
            "range": "± 2107",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303340,
            "range": "± 1643",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 318495,
            "range": "± 2484",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 549570,
            "range": "± 4438",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1009853,
            "range": "± 3856",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 371216,
            "range": "± 2793",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1212987,
            "range": "± 4796",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "608c740ff86cd795edcb2b6b6686254208050f16",
          "message": "fix(session): keep other players' open predictions when a drop leaves nothing to re-simulate (#1170) (#1171)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Fix a silent desync (P0, #1170) that an ordinary player drop\ncan cause with default features.\n\n**Cause.** When a re-simulation is owed at the current frame there is\nnothing to roll back, so `adjust_gamestate` reset the prediction state\nof *every* input queue and returned. If that same `advance_frame` then\nstopped at the prediction limit, nothing predicted those frames again.\nAnother player's late real input was accepted without being compared\nwith the value already simulated, so the wrong history stayed.\n\nIt needs `SaveMode::EveryFrame` (the default), 3+ players, one player\nlagging until this peer hits its prediction limit, and another dropped\nwith its last input at `current - 1`. The hot-join abort path can reach\nthe same branch.\n\n**Fix.** That branch now resets only the queues that hold a detected\nmisprediction. Their earlier frames have all arrived and matched, so\nnothing is lost. Every other queue keeps its open prediction.\n\n**Evidence.**\n\n- The new test fails on `main` for `EveryFrame` (`loaded []`: no\nrollback) and passes here. `Sparse` was never affected; the test covers\nit as a behavior check.\n- The fresh-context reviewer ran a randomized probe (not committed):\n11,998 four-player drops over windows 1-8, input delays 0-2 and both\nsave modes, compared with the true inputs. Divergent histories: 295 with\nthe old behavior, 0 with the fix.\n\n**CAP:** no posture change. **Risk.** A queue could keep stale\nprediction state; a kept prediction equals what a reset would recompute,\nbecause every arrival so far matched it. **Rollback.** Revert.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed; a comment in `Rollback.tla` now quotes the\nnew call)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `drop_at_the_current_frame_keeps_other_players_open_predictions`\n\n**Manual testing performed, on the final tree:**\n\n- `cargo tfull` 4,153 passed; nextest with `tokio,json,hot-join` 4,138\npassed; doctests; script tests 3,675 passed, 2 skipped.\n- Rustdoc with `-D warnings`; public API census unchanged; model impact\nnone; changelog, doc-claims and link checks; full agent preflight. TLC\nwas not run locally (comment-only change).\n\n## Related Issues\n\nFixes #1170. Found while testing #1148.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-23T23:55:29Z",
          "tree_id": "54b6364c32fbe9f26bf1ffe2116e20ffd0bc097e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/608c740ff86cd795edcb2b6b6686254208050f16"
        },
        "date": 1798071038981,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 53,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 185,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 390,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 83,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 98,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 127,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 185,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 249,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 354,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 492,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 237,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 315,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 454,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 579,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 382,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 615,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 872,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 615,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 633,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 296,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32570,
            "range": "± 190",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 149083,
            "range": "± 426",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26882,
            "range": "± 103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24805,
            "range": "± 101",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 138248,
            "range": "± 1900",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 130158,
            "range": "± 584",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50638,
            "range": "± 370",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 369968,
            "range": "± 5359",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241979,
            "range": "± 962",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1594602,
            "range": "± 62191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 48552,
            "range": "± 97",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51345,
            "range": "± 135",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 89934,
            "range": "± 6328",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 171449,
            "range": "± 1560",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 61540,
            "range": "± 263",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 210781,
            "range": "± 1369",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 234578,
            "range": "± 891",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 250782,
            "range": "± 2035",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 433078,
            "range": "± 1726",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 802803,
            "range": "± 3754",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 292422,
            "range": "± 1938",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 965305,
            "range": "± 7129",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "6705f87d44be60b9fefe9193ae47e86aa34b30fc",
          "message": "fix(hot-join): deliver a join's outcome even after the next serve opens (#1148) (#1172)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Fix #1148 (operator-approved): with two hot-joiners queued in\na mesh of 4+ machines, one lost `JoinCommitted` or `JoinAborted` could\nstrand a joiner until it timed out, or make a survivor guess the outcome\nwrongly.\n\n**Cause.** The coordinator kept one record of the last join's outcome,\nand the next serve could replace it one poll later. After that nobody\nanswered the first joiner.\n\n**Fix.**\n\n- **A joiner is always answered.** The coordinator keeps the last\noutcome per joiner address and answers every repeated snapshot ack from\nit, even while another join is being served.\n- **After a commit, the next serve waits** until the joiner has sent\ninput from its first live frame and every running survivor has\nacknowledged. The wait is bounded by the serve timeout, so a peer that\nnever answers cannot block other joins for good.\n- **A commit now also requires a later snapshot frame for the next\nserve**, as an abort already did. Survivors order attempts by frame\nalone.\n\n**Evidence.** Seven new tests. The commit-loss tests failed on the\nunfixed code (recorded in #1148). Each of nine hand-made mutations of\nthe new logic fails at least one of them.\n\nThe first version of this fix treated a new `JoinRequest` as proof that\nthe joiner had heard an abort. A fresh-context reviewer broke it with a\nrequest that was already in flight, so that evidence is gone. The\nreviewer re-ran 40 variants of that case on this version and every\njoiner completed.\n\nThis work also found #1170 (silent desync, merged in #1171) and #1169 (a\njoiner can tear itself down when another slot is dead; open).\n\n**CAP:** PC/EC as before. The change delays a join and never guesses an\noutcome. **Risk.** Queued joins can start later after a commit.\n**Rollback.** Revert; no wire change.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- `npeer_next_serve_*` (5 tests) and `npeer_joiner_hears_*` (2 tests) in\n`src/sessions/p2p_session/tests.rs`\n\n**Manual testing performed, on the final tree:**\n\n- `cargo tfull` 4,160 passed; nextest with `tokio,json,hot-join` 4,145\npassed; doctests; script tests 3,675 passed, 2 skipped.\n- Rustdoc with `-D warnings`; public API census unchanged; model impact\nnone; changelog, doc-claims and link checks; full agent preflight.\n\n## Related Issues\n\nFixes #1148. Relates to #1169, #1170.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T00:36:50Z",
          "tree_id": "a10b26252351d3757042251fa358c27f9e731f0f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/6705f87d44be60b9fefe9193ae47e86aa34b30fc"
        },
        "date": 1798073492105,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 29,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 112,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 57,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 74,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 112,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 146,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 215,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 82,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 125,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 146,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 180,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 200,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 252,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 303,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 159,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 215,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 300,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 372,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 83,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 379,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 665,
            "range": "± 55",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 976,
            "range": "± 61",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 13,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 448,
            "range": "± 73",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 448,
            "range": "± 166",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 70,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 223,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24582,
            "range": "± 159",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 113162,
            "range": "± 569",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 20275,
            "range": "± 1129",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18998,
            "range": "± 2650",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 114200,
            "range": "± 22246",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 99817,
            "range": "± 9354",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 37588,
            "range": "± 284",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 346943,
            "range": "± 4920",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 174022,
            "range": "± 3431",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1477226,
            "range": "± 178065",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 35462,
            "range": "± 985",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 38274,
            "range": "± 4307",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 67066,
            "range": "± 1267",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 127589,
            "range": "± 2716",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 44152,
            "range": "± 722",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 149578,
            "range": "± 3265",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 171241,
            "range": "± 4657",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 184083,
            "range": "± 3014",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 326334,
            "range": "± 2230",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 578329,
            "range": "± 16967",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 209494,
            "range": "± 19902",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 700757,
            "range": "± 13771",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "ecb3e35e3cbd99d8a161245b868b030a148b977b",
          "message": "fix(session): a halted session no longer confirms frames it can never correct (#1138) (#1174)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Fix #1138 (operator-approved, 2026-12-23, choosing the more\ncorrect option): after a session fails closed, `confirmed_frame()` could\nreport frames whose states the application still holds wrong.\n\n**Cause.** The ceiling set at the halt sees only a rollback that is\npending at that moment. It misses five cases:\n\n- **a dropped rollback:** an advance completes a rollback, then fails,\nand the `Err` drops the requests;\n- **a later correction:** gossip lowers a dropped player's last frame\nafter the halt;\n- **a refused correction:** a hot-joiner learns of a disconnect from\nbefore its snapshot, which it has no history to redo. In an existing\ntest it reported frame 18 when the states were wrong from frame 4;\n- **a refused removal:** the other survivors may apply a removal cut\nthat this session refused because it had already confirmed past it, or\ngave up before it heard the cut;\n- **its own removal:** a certificate that removed or left out this\nsession names the cut, but the session kept its value above it. In a\nsimulated one-way partition the isolated peer reported 104 when the mesh\nagreed only through 95; it now reports 95.\n\n**Fix.** A halted session now tracks the last frame it can vouch for.\n\n- `confirmed_frame()` and `confirmed_inputs_for_frame()` stop there.\n- A session that hears a certificate after it halted lowers its value\nonly with the evidence that would halt a running session (two members),\nand acknowledges it only then, because the ack stops the other copies.\n- The internal value that the drop and hot-join protocols use does not\nchange.\n- An exported replay keeps its frames, with no checksum from that frame\non. Before, rows recorded before the halt could keep the checksum of a\nwrong state. This replaces the separate checksum handling from #933.\n\n**Evidence.** The first two cases failed on the unfixed code (recorded\nin #1138). A fresh-context reviewer broke the first version by running\ncode: it found the last two cases and the replay checksum gap, and all\nare fixed here. Each hand-made mutation of the new logic (30) fails at\nleast one test.\n\nCodeRabbit found that an attempt discarded after the halt lost its cut.\nFixing that showed the last case. The reviewer then broke the first\nversion of that fix (one forged certificate could pull a halted\nsession's value to 0) and found that certificates for a closed attempt\nwere ignored. Both are fixed, and its last pass on 13b3c1be reports no\nCritical or Major finding.\n\n**Known limits, filed as #1177 (P3):** certificate copies heard before\nthe halt are not all kept as evidence, and a hot-joiner does not know\nthe cuts of removals it imported. Older problems found on the way:\n#1175, #1176.\n\n**CAP:** PC/EC as before; no posture change. **Risk.** A halted session\nreports a lower `confirmed_frame()` than before. Running sessions are\nunaffected. **Rollback.** Revert; no wire change.\n\n**Session note.** The operator signed off up to 10 CI rounds for this PR\non 2026-12-24.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: mapped tests` — `confirmed_frame` is mapped to\n`coordinated-barrier` and `double-failure-relay`. The models describe\nthe internal fold, which does not change. New mapped tests check that.\n`provisional-ready` and `coordinator-failover` gained mapped tests for\nthe certificate path. Their scopes say the halted public value is not\nmodeled. TLC and Kani were not re-run, because no model or proof changed\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- Added in `src/sessions/p2p_session/tests.rs`:\n`failing_closed_after_a_dropped_rollback_does_not_confirm_its_speculative_frames`,\n`a_freeze_lowered_after_failing_closed_lowers_the_confirmed_frame`,\n`a_halted_export_voids_rows_recorded_before_the_halt`,\n`a_dropped_window_clamped_rollback_caps_at_the_first_wrong_frame`,\n`a_halted_session_stops_at_its_earliest_lost_correction`,\n`a_dropped_batch_with_two_loads_caps_at_the_lowest`,\n`refusing_a_cut_below_the_hold_stops_confirmation_at_the_cut`,\n`an_unseen_removal_certificate_stops_confirmation_at_its_cut`,\n`a_halted_session_stops_at_a_corroborated_cut_it_hears_later`,\n`a_halted_session_ignores_cuts_that_are_not_news`,\n`a_batch_that_halts_the_session_still_delivers_its_cuts`,\n`yielding_to_another_known_certificate_stops_confirmation_at_its_cut`.\n-\n`asymmetric_one_way_partition_isolated_peer_exposes_only_a_bounded_tail`\npinned the old value (the shared prefix plus the tail) and now expects\nthe shared prefix.\n- Three hot-join baseline tests gained assertions.\n- `replay_checksum_settling_stops_at_the_resimulation_window` lost its\n`discard` half, because that function is gone. The export tests cover\nthe replacement.\n\n- `resetting_detected_mispredictions_clears_the_detected_one` closes a\ngap from #1171: one mutant survived its merge-queue mutation run, and\nthis test kills it.\n\n**Checks run locally on 13b3c1be:** clippy (default and all features),\nrustdoc, `cargo tfull` (4,173 passed) and nextest with\n`tokio,json,hot-join` (4,158 passed), doctests, script tests (3,675\npassed, 2 skipped), API census, model impact, changelog, links and\npreflight all pass.\n\n## Related Issues\n\nFixes #1138. Relates to #933, #1137.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T02:43:07Z",
          "tree_id": "f9d0fb7ce41e56c7d2fff9a2c3fcd8b9e70f494d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ecb3e35e3cbd99d8a161245b868b030a148b977b"
        },
        "date": 1798081121032,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 48,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 106,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 48,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 80,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 170,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 156,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 213,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 332,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 147,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 185,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 227,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 251,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 347,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 442,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 208,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 266,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 457,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 549,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 110,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 508,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 841,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1261,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 524,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 517,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 261,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 29686,
            "range": "± 103",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 133789,
            "range": "± 1094",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 24730,
            "range": "± 74",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 22894,
            "range": "± 380",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 124321,
            "range": "± 587",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 116886,
            "range": "± 597",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 46533,
            "range": "± 208",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 191467,
            "range": "± 3228",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 207094,
            "range": "± 7832",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 849046,
            "range": "± 18337",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 44585,
            "range": "± 402",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 46980,
            "range": "± 743",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 82950,
            "range": "± 9430",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 159003,
            "range": "± 674",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 56781,
            "range": "± 159",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 191103,
            "range": "± 4314",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 200720,
            "range": "± 2213",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 217586,
            "range": "± 3501",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 388216,
            "range": "± 8332",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 750128,
            "range": "± 3787",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 264693,
            "range": "± 7092",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 896623,
            "range": "± 3211",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "152bc5e1be49dd50885dffc79c01af4bf88bb07a",
          "message": "fix(hot-join): a joiner survives an unheard peer and refuses a bad basis before the ack (#1169, #1162) (#1178)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Two fixes to how a hot-joiner starts in a mesh: #1169 (P1,\nreproduced) and #1162 (operator-approved 2026-12-24).\n\n**#1169: a joiner could end its own session.** The snapshot tells a\njoiner which players are already gone. Its endpoints did not know this\nuntil each survivor's first input arrived. If the game advanced first,\nin a mesh of 4+ machines with another dead slot, the joiner read \"nobody\nhas confirmed this drop\", treated it as a disconnect below its snapshot,\nand halted. It now seeds each live endpoint's view of every slot from\nthe statuses the snapshot carries.\n\n**#1162: a joiner acknowledged a snapshot it would later refuse.** The\nrange check on the checksum basis ran only when the snapshot was\napplied, after the mesh had committed the join. It now runs before the\nacknowledgement. An honest host never sends such a snapshot.\n\n**Also:** a test for the two mutants of `answer_npeer_snapshot_acks`\nthat survived the merge-queue mutation run of #1172.\n\n**Evidence.** Both fixes have a test that failed first (recorded in each\nissue). A fresh-context reviewer swept 720 join cases for #1169: 530\nfailed without the fix, 6 with it, and no state differed. All 6 remove a\nsurvivor whose handshake was blocked for a long time. Seven hand-made\nmutations each fail at least one test.\n\n**Simulation digest.** The hot-join trace digest in\n`tests/simulation/fleet.rs` changed on purpose. The trace diff showed\nonly the joiner's confirmed frame (known from the start instead of\nunknown for 15 steps) and three fewer packets.\n\n**CAP:** PC/EC as before; no posture change. **Risk.** A joiner trusts\nthe coordinator's view of each peer until that peer speaks; it already\ntrusted the same snapshot for its own table. **Rollback.** Revert; no\nwire change.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: ...`\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- Added: `npeer_joiner_survives_a_survivor_it_has_not_heard_from_yet`,\n`npeer_joiner_rejects_snapshot_with_out_of_range_basis_slot_before_ack`,\n`a_recorded_outcome_leaves_the_acks_of_an_open_serve_alone`.\n-\n`npeer_joiner_withholds_inputs_from_an_early_occupant_until_the_slot_reopens`:\nthe fixture now applies the occupant's requests, as a game does.\n\n**Checks run locally on 2f6ca58a:** clippy (default and all features),\nrustdoc, `cargo tfull` (4,176 passed), nextest with\n`tokio,json,hot-join` (4,161 passed), doctests, script tests (3,675\npassed, 2 skipped), API census, model impact, changelog, links and\npreflight all pass. TLC and Kani were not run: no model or proof\nchanged.\n\n**Review.** An independent review of a55a58e4 found no blockers. It\nchecked every way the apply can refuse a snapshot against the checks\nbefore the ack, and that a halted, seeded joiner does not over-report\nits confirmed frame. Its two comment fixes and an ack assertion are in\nthe last two commits.\n\n## Related Issues\n\nFixes #1169. Fixes #1162. Relates to #1148, #1172.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T03:10:54Z",
          "tree_id": "c59ac94d97bfd314028a7cfece28080319aae4d9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/152bc5e1be49dd50885dffc79c01af4bf88bb07a"
        },
        "date": 1798082752695,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 103,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 55,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 178,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 59,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 102,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 136,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 200,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 171,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 250,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 402,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 136,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 135,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 161,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 206,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 278,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 323,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 394,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 534,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 488,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 333,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 522,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 649,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 136,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 566,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 952,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1398,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 678,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 675,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 103,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 333,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 39153,
            "range": "± 340",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 178465,
            "range": "± 1131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 32231,
            "range": "± 168",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 29748,
            "range": "± 214",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 161878,
            "range": "± 318",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 152106,
            "range": "± 703",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 61445,
            "range": "± 188",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 258702,
            "range": "± 1073",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 282712,
            "range": "± 1436",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1154965,
            "range": "± 16882",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 58494,
            "range": "± 208",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 61936,
            "range": "± 294",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 107813,
            "range": "± 362",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 207095,
            "range": "± 1220",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 73628,
            "range": "± 268",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 248927,
            "range": "± 2139",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 273295,
            "range": "± 1521",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 295573,
            "range": "± 3616",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 532405,
            "range": "± 4294",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1000179,
            "range": "± 10413",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 354420,
            "range": "± 7693",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1209774,
            "range": "± 6446",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "523d5f07f22aa3d3ae072ec13cef4abdac9f70b3",
          "message": "fix(config): players on different network presets can play together (#1173) (#1179)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Item A1 of the API review #1173 (operator-approved\n2026-12-24): players on different network presets can play together.\n\n**Cause.** The handshake refuses player peers whose\n`pending_output_limit` or input-queue length differ, and the presets set\ndifferent values for both. A player on `with_high_latency_defaults`\ncould not join one on `with_lan_defaults` or `with_internet_defaults`.\n#1173 named only the limit; the new test showed the queue length as\nwell.\n\n**Fix.**\n\n- The default and every `ProtocolConfig` preset use one\n`pending_output_limit`, 256. It was 128 for `default` and `competitive`,\nand 64 for `debug`.\n- `with_high_latency_defaults` no longer changes the input queue.\n- The user guide's lossy-network recipe and the migration example no\nlonger set a 256-frame queue, which had the same problem.\n\n**Why 256 and not 128.** 128 would make mobile hosts drop a slow\nspectator sooner than today. Memory is used only while a link is behind.\n\n**What changes at runtime.**\n\n- Player links: almost nothing. With the default queue, prediction\nwindow plus input delay is at most 127, so lost inputs could reach the\nold limit only at the very edge and can no longer reach the new one.\n- A spectator that is alive but never acknowledges is dropped after\nabout 4.3 s at 60 FPS, not 2.1 s.\n- `with_high_latency_defaults` with a window plus delay above 127 now\nfails to start with a clear error, and needs the 256-frame queue set on\nevery player peer. The migration guide says so.\n\n**Evidence.** `every_pair_of_builder_presets_can_play_together` connects\nall 16 pairs. Before the fix it failed with `QueueLength { ours: 128,\ntheirs: 256 }`.\n\n**Boundary test.**\n`input_redundancy_window_recovers_at_limit_and_fails_closed_beyond`\nproves recovery at the limit and a clean failure one frame past it. It\nmoved to 256, which needs a 255-frame window and a 256-frame queue, so\nthe simulation harness now allows a window as long as its largest queue.\nIt steps 4 ms, not 8, to keep the outage under the disconnect timeout.\n\n**CAP:** PC/EC as before; no posture change. **Risk.** A peer on 0.16\npresets and one on this version refuse each other, with the reason in\nthe event. **Rollback.** Revert; no wire format change.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: ...`\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:** the preset-pair test above; the boundary test;\nexact-value tests of the presets, now also asserting that all presets\nshare the default limit.\n\n**Checks run locally:** clippy (default and all features), rustdoc and\nits private-link check, `cargo tfull` (4,177 passed), nextest with\n`tokio,json,hot-join` (4,162 passed), doctests, script tests (3,675\npassed, 2 skipped), the bench listing, API census, model impact,\nchangelog, links and preflight all pass.\n\n**Nightly probes run locally,** because PR CI does not run them: all 8\nseed shards (seed base 20261224), the fleet and census probes, and both\nsweep matrices pass. One probe fails,\n`oversized_input_fragment_loss_is_bounded_and_recovers`; it fails the\nsame way on `main` (#1133). Not run: the four-million-frame soak, which\npins its own limit of 128, and the nightly real-UDP tests.\n\n**Review.** An independent review found no Critical or Major problem in\nthis change. Its three documentation findings are fixed.\n\n## Related Issues\n\nRelates to #1173, #1044.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T03:35:01Z",
          "tree_id": "6ffb815ba484cdf15acfa0f2c2e740232d8cd16c",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/523d5f07f22aa3d3ae072ec13cef4abdac9f70b3"
        },
        "date": 1798084314275,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 37,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 64,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 208,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 84,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 118,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 106,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 147,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 250,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 208,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 290,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 465,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 135,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 168,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 187,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 225,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 309,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 330,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 404,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 575,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 265,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 352,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 516,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 655,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 129,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 609,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1026,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1547,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 728,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 723,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 103,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 317,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37565,
            "range": "± 209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 164462,
            "range": "± 779",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 31162,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 28537,
            "range": "± 152",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 151012,
            "range": "± 1395",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 142346,
            "range": "± 818",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 58338,
            "range": "± 179",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 244608,
            "range": "± 5720",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 256202,
            "range": "± 540",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1070912,
            "range": "± 15172",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 55901,
            "range": "± 209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 59563,
            "range": "± 510",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 104637,
            "range": "± 526",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 200487,
            "range": "± 1430",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 72401,
            "range": "± 452",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 244262,
            "range": "± 2594",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 251058,
            "range": "± 1461",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 266897,
            "range": "± 3797",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 479272,
            "range": "± 5299",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 929260,
            "range": "± 4954",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 322299,
            "range": "± 3587",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1108973,
            "range": "± 10096",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "a96aa82c3ad5abfcf14f62c76e9c6075263a1b52",
          "message": "refactor(api): hide five internal modules that duplicated root exports (#1173) (#1180)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** First part of item C of the API review #1173\n(operator-approved 2026-12-24): remove second public paths to the same\nitems.\n\n**Change.** `error`, `frame_info`, `input_queue`, `sync_layer` and\n`time_sync` were `pub` but `#[doc(hidden)]`. They are now `pub(crate)`.\nTheir public types were already exported from the crate root, and the\ninternal ones (`InputQueue`, `SyncLayer`, `TimeSync` and so on) from the\nunstable `__internal`.\n\n**Effect.** The API census drops from 2,929 to 2,621 symbols. All 308\nremoved rows are duplicate paths in these five modules, and every item\nkeeps a path. Nothing in our tests, benches, examples or docs used them.\nNo behavior changes.\n\nRustdoc now checks the links in these modules for private targets, so\nseven doc links became plain code or lost a redundant target.\n\n**Remaining in #1173 C:** `sessions` and `network`. `network::codec` and\n`ReplaySession`'s module are used by our own docs and tests, so those\nneed a supported path first.\n\n**CAP:** no distributed behavior touched. **Risk.** Code that imports\nfrom the hidden modules stops compiling; the fix is to import from the\ncrate root. **Rollback.** Revert.\n\n**Session note.** Third PR of this session, within the operator's limit\nof three items (2026-12-23). The lease tool still caps at two, so it\ndoes not list this PR; `chore/session-three-items` changes that.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: ...`\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (no behavior change; the API census gate covers the removed paths)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with\n`tokio,json,hot-join,sync-send` and with no features, both `-D\nwarnings`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:** none. The checked-in API census records the\nremoved paths.\n\n**Checks run locally on this tree:** clippy (default and all features),\nrustdoc and its private-link check, `cargo tfull` (4,177 passed),\nnextest with `tokio,json,hot-join` (4,162 passed), doctests, script\ntests (3,675 passed, 2 skipped), API census, model impact, changelog,\nlinks and preflight all pass.\n\n**Review.** An independent review found one Major problem, the broken\ndoc links, which is fixed. It also ran `cargo check` on the crates\noutside the workspace (fuzz, loom, godot-emscripten, wasm-browser-smoke,\nnetwork-peer); all compile.\n\n## Related Issues\n\nRelates to #1173.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T03:48:20Z",
          "tree_id": "26566f4bbed7cef336581733c2026d93939c7b0b",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a96aa82c3ad5abfcf14f62c76e9c6075263a1b52"
        },
        "date": 1798084975894,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 162,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 70,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 187,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 221,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 363,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 97,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 186,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 245,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 350,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 488,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 234,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 312,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 467,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 587,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 415,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 643,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 924,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 611,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 603,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 92,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 292,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32280,
            "range": "± 114",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 149458,
            "range": "± 410",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26739,
            "range": "± 98",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25050,
            "range": "± 339",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 140189,
            "range": "± 867",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 132344,
            "range": "± 743",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 49890,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370311,
            "range": "± 947",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241481,
            "range": "± 760",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1621921,
            "range": "± 63309",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 47944,
            "range": "± 369",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 50479,
            "range": "± 315",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 89309,
            "range": "± 7562",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 169396,
            "range": "± 1389",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 60687,
            "range": "± 395",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 210102,
            "range": "± 1212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 235009,
            "range": "± 5074",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 252639,
            "range": "± 2647",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 431466,
            "range": "± 2325",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 809246,
            "range": "± 65743",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 291929,
            "range": "± 1885",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 961992,
            "range": "± 6493",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "3167eaf7254fe4faa703f746bd1c1762eee2472c",
          "message": "fix(session): fail closed when a rollback cannot reach the first wrong frame (#1176) (#1181)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1176. A session kept running after a rollback that could only\npartly correct its past. If the first wrong frame was below everything\nit could still re-simulate, it fixed the frames it could reach, logged a\nwarning, and went on with a state it knew was wrong. It also reported\nthose frames as confirmed.\n\nIt now fails closed at the first wrong frame:\n\n- `advance_frame` returns `NotSynchronized`, and one `Error` violation\nnames the frame.\n- `confirmed_frame()` and replay checksums stop at that frame.\n- The check runs before the spectator flush, so spectators get no\nfurther frames.\n- `poll_remote_clients` runs the same check, so a poll that learns of\nthe problem halts at once.\n\n**Can honest peers reach it?** Not through drops, for any player count.\nOne hot-join corner (4 or more players and a second failure during a\njoin) cannot be ruled out, but no run reached it. The measurements are\n[on the\nissue](https://github.com/Ambiguous-Interactive/fortress-rollback/issues/1176#issuecomment-8020666401).\n\n**Not changed:** if the application never fills the save a rollback\nneeds, the advance still returns an error and retries. Until the save\narrives, `confirmed_frame()` and the replay are not capped. \"Rollback\nreach\" in `docs/specs/confirmed-frame-fold.md` says so.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: docs/specs/verification-manifest.toml` — two new tests\nare mapped to the six components this touches\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: 17 hand mutants of the new logic are all caught\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- New tests cover the halt in the advance, in the poll, in a paused\nhot-join coordinator and before the spectator flush. Controls show that\na correction at the window floor, and lockstep, keep running. The first\nset failed on main; the table is on the issue.\n- Eight older unit tests expected the session to run on after a partial\ncorrection. They now expect the halt and keep their other checks.\n- Review found that the first version wrongly halted a healthy session:\nsparse saving, a one-frame window, and `recover_confirmed_inputs()`\nbefore the first advance. That is fixed, and\n`recover_confirmed_inputs_before_the_first_advance_keeps_the_session_running`\ncovers it.\n\n**Manual testing performed:**\n\n- Full suite with `tokio,json,hot-join`: 4,169 passed, 78 skipped.\n\n## Related Issues\n\nFixes #1176\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T05:32:57Z",
          "tree_id": "dedbfc52683bda5c46ddb86899cb33918d5129c4",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/3167eaf7254fe4faa703f746bd1c1762eee2472c"
        },
        "date": 1798091179029,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 72,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 36,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 62,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 73,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 113,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 131,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 178,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 241,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 63,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 93,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 149,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 176,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 211,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 251,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 320,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 168,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 218,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 310,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 389,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 87,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 393,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 674,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 962,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 457,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 441,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 232,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24664,
            "range": "± 200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 114494,
            "range": "± 1003",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 20586,
            "range": "± 219",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18600,
            "range": "± 396",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 106472,
            "range": "± 1019",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 98617,
            "range": "± 1478",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 38688,
            "range": "± 151",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 353817,
            "range": "± 4211",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 181914,
            "range": "± 1229",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1487262,
            "range": "± 43420",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 36897,
            "range": "± 227",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 38077,
            "range": "± 529",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 68401,
            "range": "± 324",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 131547,
            "range": "± 1010",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 46583,
            "range": "± 267",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 156308,
            "range": "± 1078",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 177273,
            "range": "± 2833",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 185433,
            "range": "± 3448",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 325698,
            "range": "± 2734",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 609177,
            "range": "± 2477",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 217712,
            "range": "± 1848",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 734293,
            "range": "± 5706",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "1eafb828b4bdd897b5ceb388f196c3bd900d5a02",
          "message": "fix(ci): format and doc links for Rust 1.101 (#1184) (#1185)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nRust 1.101.0 became `stable` and broke two CI checks on existing code.\nThis PR makes both pass again:\n\n- `cargo fmt` with 1.101: builder chains are indented differently. Test\nfiles only.\n- Three links in module docs (`src/rle.rs`, `src/clock_lease.rs`) that\nthe new rustdoc rejects.\n\nNo behavior changes. #1182 waits for this PR.\n\n## Type of Change\n\n- [ ] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [ ] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [ ] 🧪 Test (adding or updating tests)\n- [x] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n- [ ] `updated: <spec/proof>` — the model, proof, or mapped test is\nupdated in this PR\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy** (no logic changed)\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (the two CI checks are the test)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [ ] I have added an entry to `CHANGELOG.md` for user-facing changes\n(nothing user-facing)\n\n## Testing\n\n**Tests added/modified:**\n\n- None. Existing tests are only reformatted.\n\n**Manual testing performed, all on rustc 1.101.0:**\n\n- Full suite with `tokio,json,hot-join`: 4,169 passed, 78 skipped.\nDoctests pass.\n- Clippy with and without features, the rustdoc link check, and full\nagent preflight.\n\n## Related Issues\n\nCloses #1184\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T17:53:13Z",
          "tree_id": "273978d71f67972ff05597d9995be4877e491b48",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/1eafb828b4bdd897b5ceb388f196c3bd900d5a02"
        },
        "date": 1798135633474,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 74,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 111,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 26,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 43,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 55,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 76,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 216,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 57,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 64,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 73,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 107,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 129,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 181,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 204,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 235,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 297,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 166,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 198,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 289,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 368,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 63,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 82,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 395,
            "range": "± 86",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 626,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 925,
            "range": "± 56",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 21,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 482,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 477,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 74,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 230,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 25020,
            "range": "± 182",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 115616,
            "range": "± 2876",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 20844,
            "range": "± 94",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 19199,
            "range": "± 131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 107528,
            "range": "± 602",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 101594,
            "range": "± 11052",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 39272,
            "range": "± 6479",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 361110,
            "range": "± 4690",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 184151,
            "range": "± 2081",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1607309,
            "range": "± 92028",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 37716,
            "range": "± 233",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 39632,
            "range": "± 519",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 69137,
            "range": "± 816",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 132965,
            "range": "± 9015",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 47457,
            "range": "± 500",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 157550,
            "range": "± 2454",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 179383,
            "range": "± 7875",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 188462,
            "range": "± 8610",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 325312,
            "range": "± 23309",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 604036,
            "range": "± 4571",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 220810,
            "range": "± 15195",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 720095,
            "range": "± 14158",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "f7fd82665b62cffef9ee77495b97dd8bfbfea6af",
          "message": "fix(hot-join): a halted host turns joiners away (#1175) (#1182)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: #1185, then this PR.** It contains #1185's commit until\nthat merges.\n\nFixes #1175. A host that failed closed never advances again, but it\nstill accepted hot-joins. The joiner was told it had joined a session\nthat was already dead. The path for 3 or more players had the same bug.\n\n**Host.** Once halted, it aborts an open join, opens no new one, and\nsends the joiner a Goodbye. A rebuilt joiner is turned away the same\nway. A join that committed before the halt is still announced.\n\n**Joiner.** Some joiners ignored that Goodbye and waited forever: those\nusing `ContinueWithout`, including in meshes of 3 or more. A joiner that\nhas not applied a snapshot now ends and reports `Disconnected` when its\nhost says goodbye, for any reason.\n\nThere is one exception. A joiner in a mesh of 3 or more may already have\nbeen committed by a coordinator that then left. The survivors count on\nthat joiner, and halt if it goes silent. So it waits up to 10 more polls\nfor the commit, and a commit wins over the Goodbye.\n\n**Not changed:** a `ContinueWithout` joiner that already applied its\nsnapshot, or whose Goodbye is lost, can still fail closed to\n`Synchronizing` without a `Disconnected` event.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [ ] ✨ New feature (non-breaking change that adds functionality)\n- [ ] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] 📚 Documentation (changes to documentation only)\n- [ ] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n- [ ] 🔧 CI/Build (changes to CI configuration or build process)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: docs/specs/verification-manifest.toml` — two new tests\nare mapped to the five components that share `handle_event_inner`\n- [ ] `waived: <reason + approver>` — a named maintainer approved the\nexception and it is recorded in the tracked issue/PR\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: hand mutants, results in a comment\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:**\n\n- Four tests cover a request and an ack that arrive after the halt, for\n2 players and for 3. All four failed before the fix; the table is on the\nissue.\n- `a_commit_outlives_a_goodbye_from_a_coordinator_that_left` covers a\nregression that review found in the first version. It failed on that\nversion.\n- Controls: an earlier commit is still announced, a live player's stray\nrequest does not disconnect it, a Goodbye from anyone but the host\nchanges nothing, and a snapshot that arrives with the Goodbye is not\napplied.\n\n**Manual testing performed:**\n\n- Full suite with `tokio,json,hot-join`: 4,179 passed, 78 skipped.\n\n## Related Issues\n\nFixes #1175\n\n---\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T17:57:46Z",
          "tree_id": "720d826fedce20fa2f162077d6d2476ee80ba040",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/f7fd82665b62cffef9ee77495b97dd8bfbfea6af"
        },
        "date": 1798135998285,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 144,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 199,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 269,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 258,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 358,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 525,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 165,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 174,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 185,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 303,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 387,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 478,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 579,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 313,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 443,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 606,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 772,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 154,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 444,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 729,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1039,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 768,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 790,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 115,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 355,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43105,
            "range": "± 284",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 192578,
            "range": "± 1206",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35622,
            "range": "± 285",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32830,
            "range": "± 88",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 182338,
            "range": "± 1434",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 173497,
            "range": "± 994",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67397,
            "range": "± 214",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 451358,
            "range": "± 3696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 315838,
            "range": "± 4849",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1933100,
            "range": "± 53906",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64250,
            "range": "± 327",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67727,
            "range": "± 744",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 118514,
            "range": "± 1380",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 222657,
            "range": "± 770",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 82744,
            "range": "± 535",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 279312,
            "range": "± 2467",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 305331,
            "range": "± 987",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 311936,
            "range": "± 2689",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 535594,
            "range": "± 1958",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1000139,
            "range": "± 6848",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 368448,
            "range": "± 3296",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1214643,
            "range": "± 25543",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "cefa8046de01d203c5be986fa5c2e06fac418089",
          "message": "fix(session): stop trusting relay floors from before a joiner left the fold (#1167) (#1190)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Never trust a relay's confirmed-frame floor from before an\nendpoint left the fold (#1167).\n\n**Problem.** A survivor that reopens a hot-joiner's slot has the joiner\nin its fold before the host commits the join. In a mesh of 5 or more\nplayers with another drop outstanding, the prune check missed three ways\nfor that attempt to end:\n\n- The joiner dies. Its endpoint is pruned and re-armed within one poll,\nand the rebuild loses the \"was running\" flag.\n- The host aborts the serve. The slot is reserved again while the\njoiner's endpoint keeps running.\n- The survivor misses the abort. It closes the old attempt and reopens\nthe slot in one poll, on the retry's directive.\n\nRelay floors from before that point stayed fresh, so the survivor\nskipped the new floor round. For ordinary drops, the reset also came\nonly at the next check, so `confirmed_frame()` called right after a poll\ncould fold a stale floor.\n\n**Change.** The reset runs at the step that takes an endpoint out of the\nfold: `disconnect_player_at_frames` for a drop,\n`restore_pre_reopen_frozen_state` for an aborted attempt, and\n`apply_buffered_npeer_snapshot` for a joiner whose snapshot reserves an\nendpoint that already runs. The per-poll check stays as a backstop. It\nnow tracks fold membership (running and not reserved) instead of\n\"running\", and `rearm_for_rejoin` keeps the last observed value. A\nreserved endpoint that stops was never in the fold, so it no longer\ntriggers a round.\n\n**CAP:** consistency over availability. The survivor holds confirmation\nfor about one round trip after such an exit. **Risk.** An extra floor\nround after an aborted join. **Rollback.** Revert; nothing on the wire\nchanges.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [ ] `none` — no mapped production path or symbol changed\n- [x] `updated: docs/specs/confirmed-frame-fold.md` and the mapped tests\nbelow. The hot-join reopen is outside both relay TLA+ models, as the\nspec already states.\n- [ ] `waived: <reason + approver>`\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness: the session tests failed before the fix, and six hand mutants\nare killed (no carry-over across the re-arm, ignoring the reservation,\nignoring whether it runs, and dropping any of the three immediate\nresets)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with no features and with\n`tokio,json,hot-join,sync-send`)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [ ] I have updated relevant examples in the `examples/` directory\n(n/a)\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added:** four with five real sessions driven through the public\nAPI (`reopened_joiner_death_…`, `aborted_serve_of_a_live_joiner_…`,\n`unheard_serve_abort_…` and\n`dropped_player_resets_every_relays_floor_freshness…`),\n`npeer_joiner_snapshot_apply_resets_relay_floor_freshness`, and two unit\ntests of `detect_fold_exit`.\n\n**Checks run locally on this commit:** clippy (default and all\nfeatures), nextest with `tokio,json,hot-join` (4,202 passed) and `cargo\ntfull` (4,201 passed), doctests, rustdoc and its link check, script\ntests (3,675 passed, 2 skipped), model impact, API census, changelog,\nlinks and preflight all pass.\n\n**Review.** The first reviewer disproved my initial claim that this was\nunreachable, with a reproduction. A second found the missed-abort case,\nand a third the joiner's snapshot apply. All are fixed here.\n\n## Related Issues\n\nCloses #1167.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-24T23:05:42Z",
          "tree_id": "c144ada6275b9ae47fc563f015f257d1605563ba",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/cefa8046de01d203c5be986fa5c2e06fac418089"
        },
        "date": 1798154405735,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 111,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 94,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 121,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 191,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 240,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 381,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 101,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 156,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 268,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 355,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 504,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 230,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 315,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 454,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 563,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 397,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 637,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 898,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 34,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 628,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 624,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 94,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32327,
            "range": "± 62",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 149697,
            "range": "± 568",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26766,
            "range": "± 111",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24866,
            "range": "± 980",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 138513,
            "range": "± 654",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 130736,
            "range": "± 834",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50240,
            "range": "± 177",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 369399,
            "range": "± 830",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 241049,
            "range": "± 1214",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1596323,
            "range": "± 64502",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 48691,
            "range": "± 107",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51450,
            "range": "± 311",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 90621,
            "range": "± 565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 172463,
            "range": "± 2191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62482,
            "range": "± 481",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 213892,
            "range": "± 1253",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 238231,
            "range": "± 746",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 252866,
            "range": "± 1436",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 437509,
            "range": "± 2192",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 809268,
            "range": "± 5212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 295578,
            "range": "± 2070",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 982559,
            "range": "± 6518",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "be3b12839b9f7312a13baa6fe540d13989a12023",
          "message": "refactor(api): hide the sessions and network module paths (#1173) (#1192)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Goal.** Rest of part C of the API review #1173 (operator-approved):\nhide the duplicate paths under `sessions` and `network`, so that every\npublic item keeps one path outside the unstable `__internal`.\n\n**Change.** Both modules were `pub` but `#[doc(hidden)]`. They are now\n`pub(crate)`.\n\n- The wire codec had no other path and is used by custom transports, so\nit moves from `network::codec` to `fortress_rollback::codec`, now\ndocumented.\n- The few test-only items without another path move to `__internal`:\n`CompressionError`, `MAX_DELTA_DECODED_FRAMES`, `try_encode`,\n`try_delta_encode`, `HostileGossipDiagnostic` and\n`MAX_COORDINATED_DROP_TRACE_EVENTS`.\n- `tokio_socket::TokioUdpSocket` and everything else already had a\nsupported path.\n\nNo behavior changes.\n\n**Effect.**\n\n| | Before | After |\n| --- | --- | --- |\n| Public symbols (API census) | 2,627 | 1,986 |\n| Crate download (`.crate`) | 605,689 bytes | 605,680 bytes |\n| Unpacked | 2,588,056 bytes | 2,586,750 bytes |\n\n**CAP:** no distributed behavior touched. **Risk.** Code that imports\nthrough the hidden modules stops compiling; `docs/migration.md` lists\nthe replacements. **Rollback.** Revert.\n\n**Order.** #1190 and #1191 are merged; this is the last of the three.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n- [ ] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (no proof changed)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [ ] I have added tests that prove my fix is effective or my feature\nworks (no behavior change; the API census gate covers the paths)\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings (run with no features and with\nCI's all-feature set)\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n- [x] My changes generate no new compiler warnings\n\n## Testing\n\n**Tests added/modified:** imports only. The checked-in API census\nrecords every removed and added path.\n\n**Manual testing performed:** `cargo nextest run` with\n`tokio,json,hot-join` (4,202 passed) and `cargo tfull` (4,201 passed),\ndoctests (169 passed), rustdoc and its link check, clippy with no\nfeatures and with CI's all-feature set, the script tests, and `cargo\ncheck` on the six crates outside the workspace. An independent reviewer\nfound that `trace-validation` did not compile, two doctests used the old\npath, and `try_encode` had lost its only path. All are fixed here.\n\n## Related Issues\n\nRelates to #1173 (A2 and B remain open).\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T00:09:34Z",
          "tree_id": "246e438ed58c01cb51424c74c1e423f7ce0fc894",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/be3b12839b9f7312a13baa6fe540d13989a12023"
        },
        "date": 1798158206353,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 145,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 190,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 280,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 277,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 351,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 526,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 154,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 185,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 335,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 423,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 481,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 596,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 776,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 351,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 432,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 612,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 775,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 116,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 158,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 439,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 735,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1044,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 783,
            "range": "± 53",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 782,
            "range": "± 145",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42879,
            "range": "± 315",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191516,
            "range": "± 1021",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35234,
            "range": "± 251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32303,
            "range": "± 168",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 180034,
            "range": "± 2017",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 169538,
            "range": "± 1225",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68784,
            "range": "± 408",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 451149,
            "range": "± 3548",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 313945,
            "range": "± 2931",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1936022,
            "range": "± 57417",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64815,
            "range": "± 244",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67411,
            "range": "± 433",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 119304,
            "range": "± 2389",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 226346,
            "range": "± 1289",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83444,
            "range": "± 312",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 282729,
            "range": "± 1145",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303858,
            "range": "± 1979",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 312741,
            "range": "± 2387",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 536019,
            "range": "± 3745",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1006439,
            "range": "± 20717",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 371924,
            "range": "± 2348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1225661,
            "range": "± 18619",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "06399e57250b64f23d2eebf52065ecacd4530bfa",
          "message": "fix(hot-join): refuse joins for a slot that shares its address (#1186) (#1193)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nFixes #1186. **Merge order: first of three this session.**\n\nA hot-join request for a reserved slot whose address also holds another\nslot went wrong in three ways:\n\n- a live player at that address was disconnected (2 machines);\n- the whole mesh stopped until the serve timed out (3+ machines);\n- when the join completed, for example for one slot of a departed couch\nco-op peer, the match desynced.\n\nThe cause is shared. A joiner sends input for exactly one player, but an\nendpoint splits each packet over every slot it owns.\n\n**Can anyone use this layout legitimately? No.** It looks fine while\nexactly two frames are in flight, and desyncs otherwise. Evidence and\nthe full reasoning are on the issue.\n\n**Fix, in both places:**\n\n- `start_p2p_session` rejects a reserved slot that shares its address\nwith another remote player.\n- The host refuses such a request at runtime too, because the slots of a\ndropped couch co-op peer become reserved after the build. A live\nplayer's request is ignored. A joiner is turned away at once instead of\nwaiting forever.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\nThe builder now returns an error for a layout that could only desync.\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` reports no\nmapped change\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added** (each failed first on be3b1283, except the halted-host\ncases):\n\n- `a_join_request_from_a_live_player_opens_no_serve`: running and halted\nhost, 2 and 3+ machines. The halted cases already passed since #1182 and\nstay as controls.\n- `a_joiner_for_a_slot_that_shares_its_address_is_turned_away`: 2 and 3+\nmachines.\n- `a_reserved_slot_that_shares_its_address_is_rejected`: the builder,\nwith a spectator at the same address as the accepted control.\n\n**Checks:** 4,204 tests (`tfull`) and 4,189 (`tokio,json,hot-join`)\npass, as do doctests, rustdoc, clippy with no features and with the\nexact `ci-rust.yml` set, the script tests and the full preflight. Six\nhand mutants of the new logic were all killed.\n\n**Risk:** a session built with the rejected layout now fails at start.\n**Rollback:** revert this PR.\n\n## Related Issues\n\nFixes #1186\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T02:01:27Z",
          "tree_id": "b5497a7176567bbfb7d09ebd90641e128dbd4bd8",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/06399e57250b64f23d2eebf52065ecacd4530bfa"
        },
        "date": 1798164940649,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 122,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 79,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 120,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 240,
            "range": "± 51",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 200,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 271,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 359,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 509,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 153,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 183,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 256,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 307,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 386,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 584,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 770,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 309,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 414,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 599,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 764,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 108,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 461,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 735,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1018,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 749,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 781,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 353,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 43341,
            "range": "± 380",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 193083,
            "range": "± 1379",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35192,
            "range": "± 370",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32284,
            "range": "± 171",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 178019,
            "range": "± 1216",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 170223,
            "range": "± 973",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67739,
            "range": "± 986",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 452050,
            "range": "± 4432",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 313514,
            "range": "± 20077",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1933810,
            "range": "± 54406",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 65860,
            "range": "± 416",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69123,
            "range": "± 563",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121047,
            "range": "± 561",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 228771,
            "range": "± 1198",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 84858,
            "range": "± 358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 283039,
            "range": "± 1220",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 308177,
            "range": "± 2856",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 314612,
            "range": "± 4108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 546047,
            "range": "± 5073",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1010212,
            "range": "± 4808",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 372941,
            "range": "± 1907",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1230256,
            "range": "± 4725",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "560a6ce0e2e633d07824954e1a9da092dc699570",
          "message": "refactor(api): name halt_and_disconnect and keep one form per method (#1173) (#1197)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nCloses #1173 (parts A2 and B). **Merge order: second of three this\nsession, after #1193.** Breaking, with no behavior change.\n\n| Before | After |\n| --- | --- |\n| `P2PSession::disconnect_player` | `halt_and_disconnect`, documented as\nending the session. `remove_player` stays the way to drop one player and\nkeep playing |\n| `to_json` (`Option`) and `try_to_json` (`Result`), same for `_pretty`\n| `to_json` and `to_json_pretty`, returning `Result` |\n| Two forms of each handle getter: `x()` and `x_iter()` | `x()`,\nreturning a `HandleVec` |\n| `add_local_player(usize)`, `add_remote_player(usize, addr)`,\n`add_reserved_player(addr, PlayerHandle)` | All take a `PlayerHandle`,\nand take it first |\n\n**Why the plain getters stay.** Outside `src`, our tests, examples and\ndocs call the plain form 20 times and the `_iter` form 3 times. The\nplain form also returns an owned list, so a loop over it can call\n`add_local_input`; an iterator borrows the session and cannot. It does\nnot allocate for up to eight handles, and `allocation_contract` now\nasserts that. The `_iter` forms on `PlayerRegistry` stay crate-private\nfor internal use.\n\n**One exception worth knowing:** `halt_and_disconnect` on a *spectator*\nhandle disconnects only that spectator, and the session keeps running,\nas before. The rustdoc and user guide now say so.\n\n`start_replay_session_with_validation` is unchanged.\n\nPublic symbols: 1,986 before, **1,948** after.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` reports no\nmapped change\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests changed:** call sites only, plus these.\n\n- Assertions that compared two forms of one method are gone with the\nsecond form. The values they checked are still asserted on the form that\nstays.\n- `allocation_contract`: the zero-allocation check of\n`local_player_handles_iter` moved to `local_player_handles` with eight\nplayers. The 16-player ceiling is unchanged.\n\n**Checks:** 4,204 tests (`tokio,json`) and 4,189 (`tokio,json,hot-join`)\npass, as do doctests, rustdoc, clippy with no features and with the\nexact `ci-rust.yml` set, the script tests, the API census and the full\npreflight. There is no new logic, so no hand mutants.\n\n**Risk:** callers must rename; `docs/migration.md` has a table.\n**Rollback:** revert this PR.\n\n## Related Issues\n\nCloses #1173\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T02:15:56Z",
          "tree_id": "5b2221c921c24741feeff16c1368f084ca59cead",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/560a6ce0e2e633d07824954e1a9da092dc699570"
        },
        "date": 1798165811469,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 41,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 110,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 29,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 30,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 32,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 49,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 125,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 94,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 121,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 143,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 272,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 357,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 497,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 180,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 255,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 303,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 412,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 571,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 748,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 318,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 435,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 595,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 775,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 107,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 435,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 718,
            "range": "± 19",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1005,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 742,
            "range": "± 74",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 751,
            "range": "± 62",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 114,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 354,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42936,
            "range": "± 344",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 191807,
            "range": "± 817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 35336,
            "range": "± 245",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 32794,
            "range": "± 184",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 177653,
            "range": "± 708",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 168091,
            "range": "± 1643",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 68431,
            "range": "± 300",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 450329,
            "range": "± 3242",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 311191,
            "range": "± 1557",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1928568,
            "range": "± 51299",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64350,
            "range": "± 186",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67969,
            "range": "± 233",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121902,
            "range": "± 1557",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 226691,
            "range": "± 953",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 83544,
            "range": "± 1154",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 279690,
            "range": "± 1163",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303929,
            "range": "± 2063",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 316169,
            "range": "± 2342",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 541900,
            "range": "± 2362",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 995458,
            "range": "± 7577",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 370775,
            "range": "± 4950",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1219356,
            "range": "± 6238",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "ff6ace3af147fafdb10fc3df9fb0ba0af36c94f2",
          "message": "docs(sessions): trim p2p_session and coordinated_drop comments (#593) (#1198)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\nPart of #593. **Merge order: last of three this session, after #1197.**\nComments and docs only; no code changes.\n\nTrims `src/sessions/p2p_session.rs` and\n`src/sessions/p2p_session/coordinated_drop.rs`: history, repetition, and\nwhat the code already says. Safety arguments, invariants and the\ncontract of every public item stay. Two long arguments moved to\n`docs/specs/coordinated-removal.md`, which is not packaged.\n\n| Bytes | Before | After |\n| --- | --- | --- |\n| `.crate` | 605,130 | **591,430** (−2.3%) |\n| Unpacked | 2,575,649 | **2,532,489** (−1.7%) |\n| `coordinated_drop.rs` | 217,616 | 187,890 (−13.7%) |\n| `p2p_session.rs` | 211,665 | 198,348 (−6.3%) |\n\n`p2p_session.rs` shrank less because #1166 already trimmed it.\n\n**Wrong claims fixed.** Every kept claim was checked against the code.\nThe ones that matter to users:\n\n- `network_stats` said its checksum fields hold the last comparison.\nThey hold only reports still waiting to be compared, so they are often\n`None`, even after a mismatch. The rustdoc now says so and points to\n`sync_health`. The behavior itself is #1196.\n- `advance_frame` listed an error about a remote player's handle, which\nit cannot return, and left out the one for a missing local input.\n- `last_verified_frame` and `peer_metrics` promised slightly more than\nthe code does.\n\nAnother 19 were internal comments in `coordinated_drop.rs`, for example\non who may relay a prepare and what ends an attempt. One was in\n`src/sessions/coordinated_drop.rs`, and one in the spec.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` reports no\nmapped change\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n\n## Testing\n\n**No code changed.** With comments and doc comments removed, the token\nstreams before and after are identical: 17,700 tokens in\n`p2p_session.rs` and 21,293 in `coordinated_drop.rs`. A one-token\ncontrol change is detected in each. A fresh reviewer confirmed this with\na separate comment stripper.\n\n**Checks:** 4,204 and 4,189 tests pass, as do 165 doctests, rustdoc with\nwarnings denied, rustdoc links, clippy with no features and with the\nexact `ci-rust.yml` set, the script tests and the full preflight. The\none compiled doc example in the trimmed text stays; some short examples\nmarked `ignore` are gone.\n\n**Risk:** a removed comment someone needed; it stays in git history.\n**Rollback:** revert this PR.\n\n## Related Issues\n\nPart of #593. Found on the way: #1196.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T02:25:44Z",
          "tree_id": "e6478c3a4639962d74783db4d58bedeeaf6689bc",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/ff6ace3af147fafdb10fc3df9fb0ba0af36c94f2"
        },
        "date": 1798166410314,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 113,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 69,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 90,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 184,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 351,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 99,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 121,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 190,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 244,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 267,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 360,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 484,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 226,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 307,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 436,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 563,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 608,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 864,
            "range": "± 49",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 618,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 634,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 97,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 32113,
            "range": "± 108",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 148092,
            "range": "± 980",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26393,
            "range": "± 138",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24680,
            "range": "± 130",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137020,
            "range": "± 622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 129563,
            "range": "± 303",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 49608,
            "range": "± 367",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370499,
            "range": "± 900",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 238087,
            "range": "± 4491",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1615187,
            "range": "± 62696",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 47818,
            "range": "± 172",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 49958,
            "range": "± 384",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 88797,
            "range": "± 418",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 167871,
            "range": "± 824",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 60597,
            "range": "± 322",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 209124,
            "range": "± 1403",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 231610,
            "range": "± 3948",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 248077,
            "range": "± 3065",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 427749,
            "range": "± 1741",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 789486,
            "range": "± 16565",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 287756,
            "range": "± 2635",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 953744,
            "range": "± 6716",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "49699333+dependabot[bot]@users.noreply.github.com",
            "name": "dependabot[bot]",
            "username": "dependabot[bot]"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "a01a4e4eef11dc5a21f552172d8e9cc795b9e35f",
          "message": "chore(deps): bump smallvec from 1.16.6 to 1.16.7 in /fuzz in the cargo-fuzz group (#1205)\n\nBumps the cargo-fuzz group in /fuzz with 1 update:\n[smallvec](https://github.com/smallvec/smallvec).\n\nUpdates `smallvec` from 1.16.6 to 1.16.7\n<details>\n<summary>Release notes</summary>\n<p><em>Sourced from <a\nhref=\"https://github.com/smallvec/smallvec/releases\">smallvec's\nreleases</a>.</em></p>\n<blockquote>\n<h2>v1.16.7</h2>\n<h2>What's Changed</h2>\n<ul>\n<li>fix(v1): avoid &amp;mut [T] over moved-out slots and pointer\ninvalidation in DrainFilter::next by <a\nhref=\"https://github.com/rahulku\"><code>@​rahulku</code></a> in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/970\">smallvec/smallvec#970</a></li>\n<li>error instead of looping forever by <a\nhref=\"https://github.com/GauravPawar101\"><code>@​GauravPawar101</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/973\">smallvec/smallvec#973</a></li>\n<li>bincode: don't trust the length prefix when decoding SmallVec by <a\nhref=\"https://github.com/GauravPawar101\"><code>@​GauravPawar101</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/972\">smallvec/smallvec#972</a></li>\n<li>Fix advisory by <a\nhref=\"https://github.com/alejandro-vaz\"><code>@​alejandro-vaz</code></a>\nin <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/979\">smallvec/smallvec#979</a></li>\n</ul>\n<h2>New Contributors</h2>\n<ul>\n<li><a href=\"https://github.com/rahulku\"><code>@​rahulku</code></a> made\ntheir first contribution in <a\nhref=\"https://redirect.github.com/smallvec/smallvec/pull/970\">smallvec/smallvec#970</a></li>\n</ul>\n<p><strong>Full Changelog</strong>: <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.6...v1.16.7\">https://github.com/smallvec/smallvec/compare/v1.16.6...v1.16.7</a></p>\n</blockquote>\n</details>\n<details>\n<summary>Commits</summary>\n<ul>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/e159bb3369c2271e2138d65bd805f6bf3c890af3\"><code>e159bb3</code></a>\nFix advisory (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/979\">#979</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/dd9694a119151dea34d515c4ffb84072398a1ddd\"><code>dd9694a</code></a>\nbincode: don't trust the length prefix when decoding SmallVec (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/972\">#972</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/a9e9e71d0d84af1fd784e7637472ea12ad982120\"><code>a9e9e71</code></a>\nerror instead of looping forever (<a\nhref=\"https://redirect.github.com/smallvec/smallvec/issues/973\">#973</a>)</li>\n<li><a\nhref=\"https://github.com/smallvec/smallvec/commit/3de9b2636614215f41f9a911f4fb4e110d01e0b8\"><code>3de9b26</code></a>\nfix(v1): avoid &amp;mut [T] over moved-out slots and pointer\ninvalidation in Drai...</li>\n<li>See full diff in <a\nhref=\"https://github.com/smallvec/smallvec/compare/v1.16.6...v1.16.7\">compare\nview</a></li>\n</ul>\n</details>\n<br />\n\n\n[![Dependabot compatibility\nscore](https://dependabot-badges.githubapp.com/badges/compatibility_score?dependency-name=smallvec&package-manager=cargo&previous-version=1.16.6&new-version=1.16.7)](https://docs.github.com/en/github/managing-security-vulnerabilities/about-dependabot-security-updates#about-compatibility-scores)\n\nDependabot will resolve any conflicts with this PR as long as you don't\nalter it yourself. You can also trigger a rebase manually by commenting\n`@dependabot rebase`.\n\n[//]: # (dependabot-automerge-start)\n[//]: # (dependabot-automerge-end)\n\n---\n\n<details>\n<summary>Dependabot commands and options</summary>\n<br />\n\nYou can trigger Dependabot actions by commenting on this PR:\n- `@dependabot rebase` will rebase this PR\n- `@dependabot recreate` will recreate this PR, overwriting any edits\nthat have been made to it\n- `@dependabot show <dependency name> ignore conditions` will show all\nof the ignore conditions of the specified dependency\n- `@dependabot ignore <dependency name> major version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's major version (unless you unignore this specific\ndependency's major version or upgrade to it yourself)\n- `@dependabot ignore <dependency name> minor version` will close this\ngroup update PR and stop Dependabot creating any more for the specific\ndependency's minor version (unless you unignore this specific\ndependency's minor version or upgrade to it yourself)\n- `@dependabot ignore <dependency name>` will close this group update PR\nand stop Dependabot creating any more for the specific dependency\n(unless you unignore this specific dependency or upgrade to it yourself)\n- `@dependabot unignore <dependency name>` will remove all of the ignore\nconditions of the specified dependency\n- `@dependabot unignore <dependency name> <ignore condition>` will\nremove the ignore condition of the specified dependency and ignore\nconditions\n\n\n</details>\n\nSigned-off-by: dependabot[bot] <support@github.com>\nCo-authored-by: dependabot[bot] <49699333+dependabot[bot]@users.noreply.github.com>",
          "timestamp": "2026-12-25T03:58:06Z",
          "tree_id": "f129a6b1790b958d0af3490ad96061454fc8f84d",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a01a4e4eef11dc5a21f552172d8e9cc795b9e35f"
        },
        "date": 1798171893906,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 75,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 26,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 96,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 35,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 53,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 58,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 71,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 107,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 109,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 175,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 235,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 72,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 78,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 69,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 121,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 138,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 175,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 202,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 235,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 293,
            "range": "± 23",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 213,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 207,
            "range": "± 39",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 289,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 382,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 82,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 371,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 633,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 964,
            "range": "± 24",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 15,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 424,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 427,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 67,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 215,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24469,
            "range": "± 263",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 111273,
            "range": "± 1358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 20118,
            "range": "± 851",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18371,
            "range": "± 445",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 101862,
            "range": "± 2117",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 93309,
            "range": "± 7016",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 36150,
            "range": "± 670",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 340528,
            "range": "± 6394",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 168487,
            "range": "± 5620",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1422694,
            "range": "± 86429",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 35261,
            "range": "± 2685",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 37370,
            "range": "± 509",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 64062,
            "range": "± 1241",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 122948,
            "range": "± 3441",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 43381,
            "range": "± 416",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 146002,
            "range": "± 1846",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 168636,
            "range": "± 1810",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 170619,
            "range": "± 2929",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 302718,
            "range": "± 5364",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 563570,
            "range": "± 3970",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 210028,
            "range": "± 14630",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 674254,
            "range": "± 30400",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "7e2c972b8b4688a506660371bb9ab5a9e3dab720",
          "message": "fix(protocol): pace the sync retry on its own timer (#1194, #1199) (#1211)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (then #1196, then the #593 slice).\n\n**#1194.** An endpoint that is still synchronizing sent its next\n`SyncRequest` only after `sync_retry_interval` without sending\n*anything*. Checksum reports and replies to the peer's requests also\ncounted, so they postponed the retry of a lost request, forever at\n`DesyncDetection::On { interval: 1 }`. The retry now has its own timer.\n\n**#1199.** Tests for `SyncTestSession::local_player_handle`, and a doc\nexample that asserts `Some`. The acting-source condition in\n`coordinated_drop_accept_prepare_with_act` is gone: an active drop\nattempt can never meet an acting prepare. The argument is on #1199.\n\nCloses #1194\nCloses #1199\n\n## Evidence\n\n- **Red first:** with the old timer the joiner never gets in at interval\n1 (\"the host sent 1 in all\"), and no retry leaves while checksum reports\nare sent every 10 ms.\n- **No other timer has the fault.** Details, and why checksum reports to\nendpoints that are not running stay, are on #1194.\n- **Hand mutants:** 11 of 11 caught, over every changed function body.\n- **Full suites:** 4,208 tests (`ci-rust.yml` feature set) and 4,193\n(`hot-join`), 163 doctests, 3,669 script tests, clippy with no features\nand with the exact CI set, rustdoc links, preflight. Digests also pass\non i686.\n- **Nightly simulation filter, run locally:** all 8 seed shards and the\ntargeted probes pass. It caught one stale count that PR CI cannot see\n(H-POLLCAP).\n- **TLA+:** `CoordinatorFailover`, `CoordinatorFailoverCompeting` and\n`CoordinatedDropTraceContract` pass.\n- **Review:** a fresh-context reviewer tried to refute the reachability\nargument and could not. Its findings are fixed.\n\n## Risks\n\n- **More handshake traffic on slow links.** Sync requests per endpoint\ngo from 5 to 6 at 200 to 400 ms round trip, well under the default\nwarning at 10. Sessions start sooner: at 300 ms after 60 steps instead\nof 100.\n- **Many pinned simulation numbers moved**, because each seed's timing\nshifts:\n- The digests, the severe pacing row and `sweep-v3.json` are\nre-measured. The six 2-player sweep rows had drifted earlier and only\nnow got refreshed.\n- The announced-donor row and the lagging-freeze rows needed new seeds\nto reach the same code. Their assertions did not change.\n- The input-delay lag check compares the mean of 8 seeds instead of one\nseed, with the same 1% bound. One seed varies by a few percent either\nway.\n\n**Rollback:** revert the commit. No wire or API change.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] ♻️ Refactor (code change that neither fixes a bug nor adds a\nfeature)\n- [x] 🧪 Test (adding or updating tests)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T04:43:47Z",
          "tree_id": "f373c37b3cde32383679eb6f8999bc39fbc153f9",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7e2c972b8b4688a506660371bb9ab5a9e3dab720"
        },
        "date": 1798174726456,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 142,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 122,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 180,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 265,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 217,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 301,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 474,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 113,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 148,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 189,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 228,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 319,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 335,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 408,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 589,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 270,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 350,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 541,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 670,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 98,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 127,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 614,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1026,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1536,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 730,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 727,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 102,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 311,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 37750,
            "range": "± 375",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 164345,
            "range": "± 1482",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 30680,
            "range": "± 122",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 28261,
            "range": "± 136",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 150020,
            "range": "± 1123",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 139467,
            "range": "± 706",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 57109,
            "range": "± 829",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 243933,
            "range": "± 585",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 249962,
            "range": "± 1408",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1057964,
            "range": "± 15693",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 54604,
            "range": "± 191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 57968,
            "range": "± 286",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 103462,
            "range": "± 397",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 195608,
            "range": "± 968",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 70784,
            "range": "± 344",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 237428,
            "range": "± 1029",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 242703,
            "range": "± 582",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 260425,
            "range": "± 2583",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 465107,
            "range": "± 2622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 898804,
            "range": "± 4552",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 310700,
            "range": "± 2909",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1076359,
            "range": "± 8512",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "7fe561213623681a6d3e5cb833e71fc569286dd3",
          "message": "refactor(api): remove the NetworkStats checksum fields (#1196) (#1215)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three** (after #1211, before the #593 slice).\n\n**Breaking:** removes `last_compared_frame`, `local_checksum`,\n`remote_checksum` and `checksums_match` from `NetworkStats`. They were\nfilled only from reports still waiting for comparison, so they were\nempty right after one. The check that the user guide showed missed real\ndesyncs.\n\n**Adds** one gauge, `PeerMetrics::last_verified_frame`: the newest frame\nat which this peer's checksum matched ours. The operator chose it to\nclose the one gap found: with three or more players, nothing else said\nhow far one given peer is verified.\n\nCloses #1196\n\n## Evidence\n\n- **Red first** (numbers on #1196): in 271 checks after a real desync,\n`checksums_match` reported it 0 times and `sync_health` 271 times. That\nscenario is now `sync_health_reports_a_real_desync_on_every_check`.\n- **Coverage of the four fields:** `sync_health` and `DesyncDetected`\ngive the desync, its frame and both checksums. `Pending` and `InSync`\ngive the rest.\n- **Public symbols:** 1,948 before, 1,942 after (8 paths removed, 2\nadded).\n- **Hand mutants:** 8 of 8 caught. Two were missed at first, so there\nare new tests for a spectator's statistics and for every `NetworkStats`\nvalue.\n- **Full suites:** 4,207 tests (`tokio,json`, workspace) and 4,192 (with\n`hot-join`), 163 doctests, script tests, clippy with no features and\nwith the exact CI set, rustdoc links, census.\n- **Review:** a fresh-context reviewer found only wording to fix, which\nis done.\n\n## Risks\n\n- Code that reads these fields stops compiling. `docs/migration.md` maps\neach field, and the user guide now uses `sync_health`.\n- `last_verified_frame` never goes down. After a later drop rewrites\nconfirmed history, it can name a frame compared before the rewrite. Its\ndocs say so.\n\n**Rollback:** revert. No wire change.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T04:54:43Z",
          "tree_id": "589794b9fe28722b7882ec9acb5f3f4597133e4e",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7fe561213623681a6d3e5cb833e71fc569286dd3"
        },
        "date": 1798175396929,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 67,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 183,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 152,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 223,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 353,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 118,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 135,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 190,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 245,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 269,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 362,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 492,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 224,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 334,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 476,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 597,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 97,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 125,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 379,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 617,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 847,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 614,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 616,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 35695,
            "range": "± 152",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 165595,
            "range": "± 1333",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 26306,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 24545,
            "range": "± 303",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 137466,
            "range": "± 1425",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 130621,
            "range": "± 1431",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 50093,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 368970,
            "range": "± 1496",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 239490,
            "range": "± 456",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1599666,
            "range": "± 65015",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49647,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 53143,
            "range": "± 397",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 93489,
            "range": "± 2257",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 179122,
            "range": "± 985",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62453,
            "range": "± 514",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 214632,
            "range": "± 1649",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 241663,
            "range": "± 2075",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 258973,
            "range": "± 1161",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 449255,
            "range": "± 1632",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 837259,
            "range": "± 3678",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 296585,
            "range": "± 1713",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 986422,
            "range": "± 6567",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "355ecfee5601a7f66af0b9a21e5fb1337ad7fc76",
          "message": "docs(sessions): trim builder and spectator session comments (#593) (#1216)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: last of three.** One more slice of #593: trims the\ncomments and docs in `src/sessions/builder.rs` and\n`src/sessions/p2p_spectator_session.rs`, with the method of #1198.\n\nIt removes history, repetition and what the code already says. Safety\narguments, invariants and the contract of every public item stay. Every\nclaim that stayed was checked against the code, and wrong ones are\ncorrected. Examples:\n\n- The LAN preset does not change the input delay.\n- Spectators need handles from `num_players` up.\n- A failover spectator's `network_stats` describes its first remaining\nhost.\n\nRelates to #593\n\n## Evidence\n\n- **No code changed.** The token streams without comments are identical\n(6,233 and 7,835 tokens; also in the two other Rust files touched). The\ncheck does flag a changed token.\n- **Size:**\n\n| | Before | After |\n| --- | --- | --- |\n| `.crate` | 590,633 bytes | 575,240 bytes (-2.6%) |\n| Unpacked | 2,528,647 bytes | 2,480,111 bytes (-1.9%) |\n\n- **Doc examples:** all 163 doctests pass, 42 ignored as before. No\nexample changed.\n- **Full suites:** 4,207 and 4,192 tests, script tests, clippy (no\nfeatures, and the exact CI set), rustdoc links, doc claims.\n- **Review:** a fresh-context reviewer compared the old text, the new\ntext and the code. It found three imprecise claims, one lost sentence\nand two stale references. The review bots found three more unclear\nsentences. All are fixed.\n\n**Risk:** a reader may miss a removed note; it stays in git history.\n**Rollback:** revert.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T05:18:04Z",
          "tree_id": "22c332dfdfdbf083bef9d8fa9b6549acb77a7c27",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/355ecfee5601a7f66af0b9a21e5fb1337ad7fc76"
        },
        "date": 1798176832934,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 22,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 119,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 44,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 132,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 76,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 124,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 122,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 163,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 249,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 217,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 306,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 467,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 169,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 165,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 226,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 314,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 331,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 405,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 577,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 265,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 346,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 517,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 687,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 103,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 132,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 598,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 1012,
            "range": "± 16",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1531,
            "range": "± 51",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 705,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 698,
            "range": "± 55",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 40,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 102,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 307,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 36323,
            "range": "± 595",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 159142,
            "range": "± 1143",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 29943,
            "range": "± 338",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 27692,
            "range": "± 358",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 143964,
            "range": "± 2895",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 136119,
            "range": "± 1085",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 55823,
            "range": "± 296",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 236935,
            "range": "± 1792",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 245619,
            "range": "± 1313",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1036569,
            "range": "± 14355",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 53784,
            "range": "± 430",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 56708,
            "range": "± 449",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 99505,
            "range": "± 782",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 193870,
            "range": "± 1473",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 70724,
            "range": "± 387",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 237439,
            "range": "± 1348",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 243541,
            "range": "± 1088",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 258986,
            "range": "± 805",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 470419,
            "range": "± 3131",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 887136,
            "range": "± 6251",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 309235,
            "range": "± 2588",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1061059,
            "range": "± 10672",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "a8167c3425b631754d989e84248de90337883d67",
          "message": "fix(sessions): one input delay for all local players (#1200) (#1217)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (before protocol v6 for #1195, then a\n#593 slice).\n\n**Breaking:** `P2PSession::set_input_delay` and `input_delay` take no\nplayer handle. All local players of a session share one input delay, and\n`input_delay` returns the `usize` itself.\n\n**Why:** an `Input` packet has one frame number for all of its sender's\nplayers. Two local players with different delays made the peers play\ndifferent inputs, and the session desynced at frame 2. Now this setup\ncannot be written.\n\nCloses #1200\n\n## Evidence\n\n- **Red first:**\n`p2p_set_input_delay_with_two_local_players_stays_in_sync` failed on\nmain with `DesyncDetected { frame: 2, .. }`.\n- **Uses of a per-player delay** (builder, hot-join, mid-session\nchanges, tests, examples, bindings): no networked case needs different\ndelays. With them, only a session without remote players worked, and no\ndocument promised that. The migration guide says so.\n- **Public symbols:** 1,942 before, 1,942 after.\n- **Hand mutants:** 14 of 14 caught. One was missed at first (the frame\ncount in the \"pending output is full\" error), so that test now also\nstarts from a delay above zero.\n- **Full local checks:** workspace tests, `hot-join` tests, doctests,\nscript tests, clippy with no features and with the exact CI set, rustdoc\nlinks, census, model impact.\n- **Review:** a fresh-context reviewer found nothing blocking. Its four\nsmall documentation points are fixed.\n\n## Unchanged on purpose\n\nA mid-session *increase* with more than one local player is still\nrefused (`InputDelayMidSessionMultiLocalUnsupported`). With one shared\ndelay it could be allowed, but that is new behavior and needs its own\ndecision.\n\nTwo tests are removed because the new API cannot express them: one\npassed a remote player's handle, and one pinned that two local players\ncan have different delays.\n\n**Rollback:** revert. No wire change.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n- [x] I have updated relevant examples in the `examples/` directory\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T07:12:46Z",
          "tree_id": "8a76df1d4d498284cd39e6b0a6cc410aec8b4f12",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/a8167c3425b631754d989e84248de90337883d67"
        },
        "date": 1798183749773,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 40,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 31,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 123,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 43,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 80,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 123,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 148,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 279,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 253,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 357,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 525,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 162,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 203,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 276,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 326,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 422,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 476,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 571,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 769,
            "range": "± 35",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 335,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 455,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 648,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 792,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 162,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 436,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 699,
            "range": "± 28",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1022,
            "range": "± 29",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 3,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 739,
            "range": "± 15",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 733,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 45,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42045,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 189225,
            "range": "± 2438",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 34705,
            "range": "± 801",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31956,
            "range": "± 104",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 176766,
            "range": "± 2104",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 165338,
            "range": "± 450",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67957,
            "range": "± 3083",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 452654,
            "range": "± 4157",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 312028,
            "range": "± 1628",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1927825,
            "range": "± 53426",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64991,
            "range": "± 191",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 67661,
            "range": "± 365",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121288,
            "range": "± 728",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 227789,
            "range": "± 2339",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 82970,
            "range": "± 204",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 280349,
            "range": "± 820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 303909,
            "range": "± 3421",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 319927,
            "range": "± 2282",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 541846,
            "range": "± 3844",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1009340,
            "range": "± 7567",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 367474,
            "range": "± 2613",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1203760,
            "range": "± 9541",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "292ed7ee5b53bd1aa45c3b6c1338f2849b1a21cd",
          "message": "feat(protocol)!: compare player slots in the handshake, protocol v6 (#1195) (#1218)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three** (after #1217, before a #593 slice).\n\n**Breaking:** protocol v6. The handshake compares who plays which slot.\nv5 peers are rejected at the header check, so all peers must upgrade\ntogether.\n\n**Why:** an endpoint splits each `Input` packet over the slots it\nregistered for the sender. Peers that disagreed played wrong inputs,\noften without any report.\n\n**How:** both sync messages carry a slot claim: how many slots the\nsender plays, and a digest of those slots followed by the slots it\nregistered for the receiver. The receiver compares it with the same pair\nfrom its own registration. Because the digest covers both lists, **both\nends** always reach the same verdict, also when only one of them is\nwrong. That matters with three machines, where A swaps B and C and only\nA is wrong.\n\nThere is one new `IncompatibleSessionReason` variant, `PlayerSlots {\nours, theirs }`. There is no receiver-side check, as decided. Spectator\nlinks send zeros and compare nothing.\n\nCloses #1195\n\n## Hot-join: one wrong joiner must not shut out the next\n\nA refused handshake is final for an endpoint. For a slot that waits for\na hot-joiner that is wrong: one joiner with the wrong slot would have\nshut out every later one, which main does not do. My own first version\nhad this regression, and review found two more ways into it (another\njoiner that is itself still joining, and a late packet of the wrong\njoiner).\n\nNow an endpoint whose peer may be a joiner refuses each wrong message by\nitself and continues its handshake. That covers reserved slots, slots of\npeers that left, and a joiner's endpoints to every peer but its host.\nThe refusal event is still sent once per endpoint. This also applies to\nthe reasons that existed before, such as a different FPS.\n\n## Evidence\n\n- **Red first:** the four mismatched layouts in\n`tests/sessions/slot_mismatch.rs` failed on main. All are now refused by\nevery peer with `PlayerSlots`, and no game plays a frame. This holds on\na clean network and when packets are held or lost from the first one of\nthe handshake on.\n- **Honest sessions:** the control layouts, and the hot-join, rejoin,\ndrop and spectator suites pass.\n- **Wire:** new v6 golden file; v1 to v5 golden bytes are unchanged. The\nsync messages are 10 bytes longer.\n- **Public symbols:** 1,942 before, 1,950 after: the variant and its two\nfields (each also in the prelude), and two fields of a hidden trace\ntype.\n- **Full local checks:** workspace tests, `hot-join` tests, doctests,\nscript tests, clippy with no features and with the exact CI set, rustdoc\nlinks, census: all pass.\n- **Nightly wire probes** (the filter of `ci-simulation-nightly.yml`):\n13 of 13 pass.\n- **Hand mutants** of every changed function: all caught, except two\nthat change nothing: comparing only the digest (it already covers the\ncount), and `any` for `all` over an endpoint's reserved slots (the\nbuilder rejects mixed addresses).\n\n- **TLA+:** the four `SyncHandshakeV1` models pass.\n- **Review:** three reviews by fresh reviewers. One older problem they\nfound is not fixed here: a joiner that dies in the middle of its\nhandshake leaves the slot's endpoint locked (#1219).\n\n## Tests that changed\n\nTwo #1186 tests need a layout that the handshake now refuses, to reach\nthe session's own guard behind it. They now state matching slots with a\ntest-only helper. One of them also checks the new refusal.\n\n**Rollback:** revert before a release. After a release, going back needs\nanother protocol version.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n\n## Verification Impact\n\n- [x] `updated:\nhandshake_mismatch_reports_each_field_in_locked_precedence_order` — the\nmapped test now covers the slots, as the last field compared\n\n- [x] Any new or changed proof has a RED mutation or a non-vacuity\nwitness (the hand mutants include the order and both sides of the\ncomparison)\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T09:05:52Z",
          "tree_id": "c706d7d74d7e1676347a709c7617971f965fde69",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/292ed7ee5b53bd1aa45c3b6c1338f2849b1a21cd"
        },
        "date": 1798190440425,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 32,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 114,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 67,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 184,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 222,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 353,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 114,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 125,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 146,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 190,
            "range": "± 31",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 245,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 268,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 360,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 484,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 225,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 305,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 436,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 539,
            "range": "± 30",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 92,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 613,
            "range": "± 12",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 879,
            "range": "± 36",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 611,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 601,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 294,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33579,
            "range": "± 97",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 155404,
            "range": "± 824",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27614,
            "range": "± 524",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25759,
            "range": "± 200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 145508,
            "range": "± 647",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 135474,
            "range": "± 585",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 52364,
            "range": "± 236",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370014,
            "range": "± 2615",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 248224,
            "range": "± 895",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1590882,
            "range": "± 63371",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 49697,
            "range": "± 134",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 51743,
            "range": "± 310",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 91607,
            "range": "± 712",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 176751,
            "range": "± 4820",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 62731,
            "range": "± 403",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 221499,
            "range": "± 17512",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 241592,
            "range": "± 949",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 251418,
            "range": "± 6173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 442140,
            "range": "± 25993",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 837960,
            "range": "± 15720",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 299178,
            "range": "± 1832",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 993770,
            "range": "± 8121",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "93f82d12e25e074fefd749526b498a2ccafdc937",
          "message": "docs(api): trim the comments of the crate root (#593) (#1220)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: last of three.** One more slice of #593: trims the\ncomments and docs in `src/lib.rs`, with the method of #1216.\n\nIt removes history, repetition and what the code already says. Errors,\nlimits, ordering rules and warnings of public items stay. Every changed\nsentence was checked against the code, and wrong ones are corrected.\nExamples:\n\n- `AdvanceFrame`: a player who left has `InputStatus::Disconnected`. The\ndocs named a `NULL_FRAME` marker that does not exist there.\n- `SessionState::Synchronizing`: a halted session also reports it, and\ndoes not advance again.\n- `PeerDropped`: a peer that closes the connection also causes it, not\nonly a timeout or a removal.\n- `InputDelayRecommendation`: the docs now say plainly that nothing in\nthis crate emits it.\n\nIt also corrects the `converge_frozen_era` comment in `convergence.rs`:\na freeze is never lowered below the follow before it, but it can be\nequal.\n\nRelates to #593\n\n## Evidence\n\n- **No code changed.** The token streams without comments are identical\n(6,890 and 4,443 tokens).\n- **Size:**\n\n| | Before | After |\n| --- | --- | --- |\n| `.crate` | 576,987 bytes | 569,506 bytes (-1.3%) |\n| Unpacked | 2,486,382 bytes | 2,460,232 bytes (-1.1%) |\n| Comment lines in `src/lib.rs` | 1,611 | 1,094 |\n\n- **Full suites:** workspace and `hot-join` tests, doctests, script\ntests, clippy (no features, and the exact CI set), rustdoc links, public\nAPI census: all pass. No doc example changed.\n- **Review:** a fresh-context reviewer compared the text with the code\nand found eight inexact sentences. All are fixed.\n\n**Risk:** a reader may miss a removed note; it stays in git history.\n**Rollback:** revert.\n\n## Type of Change\n\n- [x] 📚 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — no mapped production path or symbol changed\n\n## Checklist\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have run `cargo nextest run` and all tests pass\n- [x] I have updated the documentation accordingly\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T09:16:57Z",
          "tree_id": "04b8820352c11cb6e7ded641f38ba5fd9291949f",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/93f82d12e25e074fefd749526b498a2ccafdc937"
        },
        "date": 1798191089596,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 39,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 107,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 47,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 124,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 41,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 78,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 93,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 119,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 145,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 198,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 270,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 251,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 372,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 506,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 140,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 152,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 181,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 277,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 328,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 411,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 475,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 586,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 749,
            "range": "± 40",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 309,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 424,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 600,
            "range": "± 20",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 763,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 109,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 154,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 489,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 744,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1055,
            "range": "± 43",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 38,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 785,
            "range": "± 34",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 748,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 116,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 359,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42076,
            "range": "± 265",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 190507,
            "range": "± 915",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 34851,
            "range": "± 100",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 31975,
            "range": "± 377",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 176176,
            "range": "± 721",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 168675,
            "range": "± 1749",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 67044,
            "range": "± 388",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 451570,
            "range": "± 3437",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 308957,
            "range": "± 1433",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1923049,
            "range": "± 53664",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 64926,
            "range": "± 728",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 69369,
            "range": "± 295",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 121693,
            "range": "± 678",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 229711,
            "range": "± 1264",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 82361,
            "range": "± 1137",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 277888,
            "range": "± 1392",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 305927,
            "range": "± 6064",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 317683,
            "range": "± 1421",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 551959,
            "range": "± 48872",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1022128,
            "range": "± 6212",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 375395,
            "range": "± 1288",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1217458,
            "range": "± 47063",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "c2fa42ca6175214edcdafbf61c3ce2ef7674d0c9",
          "message": "fix(sessions): keep the origin of a re-queued timeout removal (#1221) (#1224)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (next: #1223, then a #593 slice).\n\nA timeout removal that lost its attempt to another removal was queued\nagain without its origin. It then counted as an explicit request and\nskipped the survivor-majority check. If the other removal had shrunk the\nsession to two machines, one of them removed the other alone, although\nthat peer was alive and connected. Both could then play on with\ndifferent histories.\n\n**Reproduced.** Three real sessions on `ContinueWithout`, no hot-join: A\ntimes out on B, B's removal of C supersedes A's attempt, the link\nrecovers, C is removed, and A then certifies B's removal alone. Before\nthe fix the new test fails with\n\n```text\nassertion `left == right` failed: A must not certify B's removal alone after its own timeout\n  left: [PlayerHandle(2), PlayerHandle(1)]\n right: [PlayerHandle(2)]\n```\n\n**Fix.** Each recorded local request now has its origin, and all three\nrequeue branches use one helper that keeps it. Only an explicit request\n(`remove_player`, or a goodbye that the session handled) makes a removal\nexplicit. In the case above, A now fails closed, as it does for any\ntimeout in a two-machine session.\n\nIf an endpoint plays several slots, a request for any of them counts,\nalso one made after the removal was queued again. A reviewer found that\ncase in the first version of this fix.\n\n**Behavior to know:** a goodbye that arrives after the same peer already\ntimed out changes nothing, because the endpoint reports only the first\nof the two. Such a removal now fails closed in a two-machine session. It\ndid so before too, unless it had been queued again.\n\nFixes #1221\n\n## CAP posture\n\nUnchanged: membership is PC/EC and fails closed. This closes a path\naround the rule. `docs/specs/consensus-posture.md` and\n`docs/reconnect-playbook.md` now say what happens to a removal that is\nqueued again.\n\n## Risks and rollback\n\nA session that used to go on alone after this sequence now stops. That\nis the documented rule. No wire or API change. Rollback: revert this\ncommit.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added/modified:**\n\n-\n`rebased_timeout_does_not_become_lone_explicit_drop_after_epoch_shrink`:\nthe three-session test from the issue.\n- The existing tests of the three requeue branches now check the origin,\nwith a new automatic case.\n- `a_rebased_removal_in_a_two_member_session_needs_an_explicit_request`:\nexplicit still succeeds with two members, automatic fails closed.\n- Hand mutants: 14 faults in the new code, each caught by a test.\n- Repeated requests (also for a join coordinator after the snapshot),\nendpoints with several slots, and a joiner before its snapshot.\n\nRun locally on `72e91839`: `cargo tfull`, the `hot-join` suite,\ndoctests, Clippy with no features and with the full set, rustdoc, script\ntests, and `agent-preflight.py --full`. The real-UDP peer tests ran too.\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T17:23:31Z",
          "tree_id": "2bf480b22fefd4e98485eea5bfdfe486ceed8458",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/c2fa42ca6175214edcdafbf61c3ce2ef7674d0c9"
        },
        "date": 1798220224419,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 85,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 111,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 91,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 87,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 123,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 176,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 162,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 241,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 367,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 96,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 97,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 121,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 157,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 205,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 260,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 272,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 370,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 503,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 222,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 306,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 454,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 570,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 101,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 123,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 383,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 604,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 929,
            "range": "± 14",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 594,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 593,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 35,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 95,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 297,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33698,
            "range": "± 160",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 157255,
            "range": "± 688",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27651,
            "range": "± 261",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25708,
            "range": "± 190",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 145249,
            "range": "± 1254",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 137754,
            "range": "± 1654",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51945,
            "range": "± 276",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 371771,
            "range": "± 772",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 250361,
            "range": "± 2051",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1612351,
            "range": "± 85870",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 50589,
            "range": "± 209",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 52580,
            "range": "± 148",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 92931,
            "range": "± 476",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 179103,
            "range": "± 813",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 63108,
            "range": "± 480",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 219475,
            "range": "± 1817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 246288,
            "range": "± 1590",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 258484,
            "range": "± 1514",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 449519,
            "range": "± 1813",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 839617,
            "range": "± 4669",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 301608,
            "range": "± 2289",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1005725,
            "range": "± 4517",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "7449bce13be77ae94fcda5ca1e8fc104b5d09d0b",
          "message": "refactor(api)!: remove InputDelayRecommendation (#1223) (#1225)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: second of three.** #1224 is merged. Next: a #593 slice.\n\nRemoves `FortressEvent::InputDelayRecommendation` and\n`EventKind::InputDelayRecommendation`. Nothing in the crate ever sent\nthis event, yet every exhaustive `match` on `FortressEvent` needed an\narm for it.\n\nChecked before the change: in `src`, the event is only declared,\nclassified, formatted and matched. Only tests constructed it.\n\n- `EventKind::COUNT` goes from 13 to 12, or from 15 to 14 with\n`hot-join`. The JSON of event counts loses its\n`input_delay_recommendation` key.\n- Tests that used the event as filler now use `WaitRecommendation`,\nwhich has the same priority.\n- The public API census goes from 1,950 to 1,940 symbols.\n- Two changelog entries about hidden modules (#1173) are now one, to\nstay within the limit of 24. No module is lost from the list.\n\nThere is no deprecation and no replacement, as approved in the issue.\nInput delay behaves as before.\n\nCloses #1223\n\n## CAP posture\n\nNot affected.\n\n## Risks and rollback\n\nCode that names the event no longer compiles. The fix is to delete the\nmatch arm; `docs/migration.md` says so. Rollback: revert this commit.\n\n## Type of Change\n\n- [x] 💥 Breaking change (fix or feature that would cause existing\nfunctionality to change)\n- [x] ♻️ Refactoring (no functional changes)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added/modified:** no new test, because this only removes an API.\nThe existing `EventKind` tests check the new count and indexes with and\nwithout `hot-join`.\n\nRun locally on this commit: `cargo tfull`, the `hot-join` suite,\ndoctests, Clippy with no features and with the full set, rustdoc, script\ntests, the API census, and `agent-preflight.py --full`.\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T17:34:58Z",
          "tree_id": "87e628ff8d7c7d90337d2173735326a832425535",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7449bce13be77ae94fcda5ca1e8fc104b5d09d0b"
        },
        "date": 1798220979618,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 86,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 22,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 23,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 24,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 39,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 112,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 19,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 20,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 54,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 68,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 95,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 120,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 184,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 150,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 224,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 373,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 84,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 96,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 145,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 186,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 251,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 266,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 340,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 489,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 229,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 310,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 446,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 557,
            "range": "± 26",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 91,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 124,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 386,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 598,
            "range": "± 10",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 880,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 30,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 616,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 617,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 34,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 93,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 293,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 33706,
            "range": "± 146",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 156226,
            "range": "± 666",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 27567,
            "range": "± 57",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 25688,
            "range": "± 58",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 143630,
            "range": "± 472",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 136594,
            "range": "± 311",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 51916,
            "range": "± 173",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 370546,
            "range": "± 924",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 248323,
            "range": "± 1474",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1598967,
            "range": "± 65365",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 50574,
            "range": "± 224",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 53037,
            "range": "± 273",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 94181,
            "range": "± 784",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 179877,
            "range": "± 1892",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 64464,
            "range": "± 622",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 221943,
            "range": "± 2844",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 245265,
            "range": "± 1721",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 257473,
            "range": "± 1692",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 450407,
            "range": "± 2776",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 840927,
            "range": "± 8128",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 301611,
            "range": "± 2759",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1009201,
            "range": "± 13918",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": true,
          "id": "5883de00610e3fd9e3322e6bf1c48364db4b035c",
          "message": "docs(sessions): trim the comments of config.rs (#593) (#1226)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: third of three.** #1224 and #1225 are merged.\n\nOne comment-trim slice for #593: `src/sessions/config.rs`. Comments and\ndocs only.\n\n| | Before | After |\n| --- | ---: | ---: |\n| Lines of `config.rs` | 1,658 | 1,221 |\n| Comment lines | 932 | 496 |\n| `.crate` (bytes) | 570,001 | 563,905 |\n| Unpacked (bytes) | 2,461,692 | 2,440,594 |\n\n\"Before\" is the commit of #1225.\n\n**Proof that no code changed:** a lexer that drops comments gives the\nsame 3,515 tokens for both versions of the file.\n\nEach claim that stays was checked against the code. These were wrong or\nout of date, and are corrected or gone:\n\n- `pending_output_limit` was described as a warning level. A peer that\nreaches it is disconnected.\n- `queue_length` \"should be a power of 2\" for speed. The length is a\nruntime value, so this gains nothing.\n- `max_frames_behind` counted from the host's current frame. It counts\nfrom the newest frame that `stream_delay` allows.\n- `sync_retry_warning_threshold` did not say that successful requests\ncount too.\n- `DisconnectBehavior` was said to cover only timeouts. It also decides\nwhat a goodbye does.\n- Two file paths named files that have moved.\n\nNew: `SaveMode` says that lockstep saves nothing for rollback in either\nmode.\n\nNo behavior bug was found in the code.\n\nPart of #593, which stays open.\n\n## CAP posture\n\nNot affected.\n\n## Risks and rollback\n\nNone at runtime. Rollback: revert this commit.\n\n## Type of Change\n\n- [x] 📝 Documentation (changes to documentation only)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n\n## Testing\n\n**Tests added/modified:** none, because no code changed.\n\nRun locally on this commit: doctests, rustdoc with warnings as errors,\nthe rustdoc link check, `cargo tfull`, the `hot-join` suite, Clippy,\nscript tests, and `agent-preflight.py --full`.\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T17:56:46Z",
          "tree_id": "a76350c05387baad24aaa14054fa3a96ba486aa6",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/5883de00610e3fd9e3322e6bf1c48364db4b035c"
        },
        "date": 1798222193793,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 16,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 76,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 18,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 17,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 16,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 100,
            "range": "± 7",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 15,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 15,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 14,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 34,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 42,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 51,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 56,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 71,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 112,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 109,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 152,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 204,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 72,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 79,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 86,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 121,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 145,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 177,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 195,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 230,
            "range": "± 5",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 291,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 160,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 210,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 288,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 362,
            "range": "± 27",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 62,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 86,
            "range": "± 6",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 373,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 620,
            "range": "± 44",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 959,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 14,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 444,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 442,
            "range": "± 8",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 12,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 27,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 65,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 220,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 24753,
            "range": "± 4510",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 110052,
            "range": "± 1320",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 19798,
            "range": "± 783",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 18403,
            "range": "± 307",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 99990,
            "range": "± 3200",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 100448,
            "range": "± 2089",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 37604,
            "range": "± 710",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 329674,
            "range": "± 18422",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 170688,
            "range": "± 986",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 1467807,
            "range": "± 42148",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 35861,
            "range": "± 660",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 36372,
            "range": "± 746",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 64700,
            "range": "± 3503",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 125220,
            "range": "± 4432",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 45611,
            "range": "± 4500",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 151102,
            "range": "± 952",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 171004,
            "range": "± 2754",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 179871,
            "range": "± 2353",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 308545,
            "range": "± 4351",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 597276,
            "range": "± 4040",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 214274,
            "range": "± 4398",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 695925,
            "range": "± 82029",
            "unit": "ns/iter"
          }
        ]
      },
      {
        "commit": {
          "author": {
            "email": "wallstop@wallstopstudios.com",
            "name": "Eli Pinkerton",
            "username": "wallstop"
          },
          "committer": {
            "email": "noreply@github.com",
            "name": "GitHub",
            "username": "web-flow"
          },
          "distinct": false,
          "id": "7867dc6d23c544fb919e8602cef1a61e3951e9d7",
          "message": "fix(protocol): let go of a joiner that dies in the middle of its handshake (#1219) (#1230)\n\nDISCLOSURE: LLM-GENERATED TEXT.\n\n## Description\n\n**Merge order: first of three** (next: #1201, then #1214).\n\nThe first good sync reply locks a reserved slot's endpoint to the\njoiner's connection ID. If the joiner died before the handshake\nfinished, nothing released that lock: the endpoint was not running yet,\nso it never reported a disconnect. Every later joiner was refused until\nthe host session ended.\n\n**Reproduced** with two real sessions. The joiner stops after the host\nhas counted one of its replies, and a new session starts at the same\naddress:\n\n```text\nafter 1 roundtrips with a dead joiner, a fresh one must join: joined false, HotJoining\n```\n\n**Fix.** While an endpoint waits for a joiner and is locked to one that\nhas not finished the handshake, it starts the handshake again once that\njoiner has been silent for the disconnect timeout (2 s by default), or\nfor four sync retry intervals if that is longer. It forgets the old\nconnection ID, the completed roundtrips and the open requests.\n\nA joiner can also say goodbye during the handshake and still finish it.\nThe endpoint then never reported its silence later, so a host that polls\nwithout advancing kept the slot closed. It now forgets such a goodbye\nwhen the handshake completes.\n\n**A live joiner is not let go:**\n\n- Any packet from it counts, also one the endpoint drops because its own\nside is not finished.\n- The four retry intervals cover a disconnect timeout shorter than the\npace of the handshake.\n- The endpoint keeps its own connection ID, so a joiner that only\nstalled can still finish.\n\nThe same endpoints are used by a mesh joiner towards its other peers,\nand after a drop, so both are covered.\n\nFixes #1219\n\n## CAP posture\n\nUnchanged. This is the handshake before a join; membership still needs\nits certificate.\n\n## Risks and rollback\n\nA replacement joiner waits until the old one has been silent for the\ntimeout. A joiner that polls slower than the four retry intervals (every\n900 ms with a 500 ms disconnect timeout, for example) no longer finishes\nits handshake. In the review's runs such a joiner did not complete its\njoin before this change either. No wire or API change. Rollback: revert\nthis commit.\n\n## Type of Change\n\n- [x] 🐛 Bug fix (non-breaking change that fixes an issue)\n\n## Verification Impact\n\n- [x] `none` — `model-impact.py affected --base origin/main` passes\n\n## Checklist\n\n### Required\n\n- [x] I have read the [CONTRIBUTING guide](../docs/contributing.md)\n- [x] I have followed the **zero-panic policy**\n- [x] I have added tests that prove my fix is effective or my feature\nworks\n- [x] I have run `cargo fmt && cargo clippy --workspace --all-targets\n--features tokio,json` with no warnings\n- [x] I have run `cargo nextest run` and all tests pass\n\n### If Applicable\n\n- [x] I have updated the documentation accordingly\n- [x] I have added an entry to `CHANGELOG.md` for user-facing changes\n\n## Testing\n\n**Tests added/modified:**\n\n- `a_joiner_that_goes_silent_mid_handshake_leaves_the_slot_joinable`:\ntwo sessions, 0 to 4 roundtrips done, then a new joiner later, a new\njoiner at once, or the same joiner after a stall.\n- Six protocol tests: a joiner that finishes after its goodbye, the\nexact timeout, what is reset, signs of life, a short disconnect timeout,\na peer that is no joiner, and an empty slot that asks only once per\nretry interval.\n- 16 hand mutants: 14 caught. One missed mutant also counts signs of\nlife in states where the new code does not read them. The other also\nforgets the goodbye for peers that are no joiners.\n\nRun locally: `cargo tfull` (with the real-UDP peer tests), the\n`hot-join` suite, doctests, Clippy with no features and with the full\nset, rustdoc, script tests, and `agent-preflight.py --full`.\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n\n---------\n\nCo-authored-by: Claude Opus 5.6 <noreply@anthropic.com>",
          "timestamp": "2026-12-25T19:22:48Z",
          "tree_id": "0f7b2edf8019f53f96c743ea7bf397e2755b9089",
          "url": "https://github.com/Ambiguous-Interactive/fortress-rollback/commit/7867dc6d23c544fb919e8602cef1a61e3951e9d7"
        },
        "date": 1798227454762,
        "tool": "cargo",
        "benches": [
          {
            "name": "Frame/new",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_null",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame/is_valid",
            "value": 0,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/10",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/100",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Frame arithmetic/add/1000",
            "value": 1,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/4",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/8",
            "value": 30,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/16",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/64",
            "value": 42,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/zeros/256",
            "value": 110,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/4",
            "value": 28,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/8",
            "value": 29,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/16",
            "value": 33,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/64",
            "value": 50,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "RLE encode/random/256",
            "value": 137,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/4",
            "value": 26,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/8",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/16",
            "value": 25,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/64",
            "value": 27,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "RLE decode/zeros/256",
            "value": 43,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/8",
            "value": 70,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/8",
            "value": 89,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/8",
            "value": 115,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/16",
            "value": 112,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/16",
            "value": 163,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/16",
            "value": 232,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_4b/32",
            "value": 193,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_4b/32",
            "value": 294,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_4b/32",
            "value": 440,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/8",
            "value": 108,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/8",
            "value": 133,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/8",
            "value": 155,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/16",
            "value": 187,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/16",
            "value": 247,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/16",
            "value": 314,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/idle_encode_8b/32",
            "value": 539,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/active_encode_8b/32",
            "value": 673,
            "range": "± 22",
            "unit": "ns/iter"
          },
          {
            "name": "Compression pipeline/fighting_encode_8b/32",
            "value": 814,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/idle",
            "value": 284,
            "range": "± 3",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/active",
            "value": 396,
            "range": "± 4",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/fighting",
            "value": 573,
            "range": "± 25",
            "unit": "ns/iter"
          },
          {
            "name": "Compression ratio analysis/roundtrip/analog",
            "value": 729,
            "range": "± 9",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/2",
            "value": 116,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_no_rollback/4",
            "value": 159,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/2",
            "value": 477,
            "range": "± 11",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/4",
            "value": 763,
            "range": "± 17",
            "unit": "ns/iter"
          },
          {
            "name": "SyncTestSession/advance_frame_with_rollback/7",
            "value": 1104,
            "range": "± 18",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/metrics",
            "value": 37,
            "range": "± 2",
            "unit": "ns/iter"
          },
          {
            "name": "Message/encoded_len",
            "value": 2,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/0",
            "value": 743,
            "range": "± 32",
            "unit": "ns/iter"
          },
          {
            "name": "P2PSession/receive_input_with_stale_frames/5",
            "value": 751,
            "range": "± 13",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=2",
            "value": 21,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=4",
            "value": 46,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=8",
            "value": 122,
            "range": "± 1",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P confirmed_frame/steady_mesh/N=16",
            "value": 378,
            "range": "± 0",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=8",
            "value": 42876,
            "range": "± 147",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P advance_frame/warmed_mesh/N=16",
            "value": 198747,
            "range": "± 2683",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=8",
            "value": 36288,
            "range": "± 274",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=7",
            "value": 33774,
            "range": "± 175",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/post_drop_mesh/N=16",
            "value": 189679,
            "range": "± 811",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P post-drop advance_frame/survivor_mesh/N=15",
            "value": 179067,
            "range": "± 890",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=8",
            "value": 66567,
            "range": "± 418",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=8",
            "value": 479994,
            "range": "± 4453",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/memory/N=16",
            "value": 315303,
            "range": "± 1207",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P full frame/udp/N=16",
            "value": 2065507,
            "range": "± 66940",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=8/k=1",
            "value": 62756,
            "range": "± 215",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=1",
            "value": 66015,
            "range": "± 482",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=2",
            "value": 117500,
            "range": "± 712",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=8/k=4",
            "value": 225835,
            "range": "± 731",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=1",
            "value": 78785,
            "range": "± 334",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=8/batch=4",
            "value": 271880,
            "range": "± 892",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_receive/N=16/k=1",
            "value": 311088,
            "range": "± 1430",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=1",
            "value": 330648,
            "range": "± 2841",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=2",
            "value": 572143,
            "range": "± 46019",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/batched_ack/N=16/k=4",
            "value": 1074153,
            "range": "± 3085",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=1",
            "value": 379754,
            "range": "± 1817",
            "unit": "ns/iter"
          },
          {
            "name": "H-16P hot path/desync_compare/N=16/batch=4",
            "value": 1270835,
            "range": "± 5560",
            "unit": "ns/iter"
          }
        ]
      }
    ]
  }
}