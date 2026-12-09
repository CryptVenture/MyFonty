# The glyph set

One ordered list of every glyph a complete font needs, used by every prompt in this folder. The order is the
**grid order of the contact sheet**: the generator lays the glyphs out left to right, top to bottom, 16 per row, and
the tracing prompt names each glyph from its position in this list. Do not reorder it in one prompt and not in the other.

* **223 glyphs** in **14 rows × 16 columns** (1 empty cell at the end of the last row).
* No space glyph is drawn: MyFonty generates `space`, `nbspace`, `.notdef` and the control glyphs itself.
* File names are `U+XXXX.svg` (hex, upper case, at least four digits). This is deliberate: `A.svg` and `a.svg` are the
  same file on macOS and Windows volumes, and some characters cannot be used in a file name at all. MyFonty reads
  `U+XXXX` names without any configuration. The ligatures are `f_i.svg` and `f_l.svg`, which MyFonty turns into `liga` substitutions.
  See [docs/GLYPH-NAMING.md](../docs/GLYPH-NAMING.md).
* Need more (Latin Extended-A, Greek, Cyrillic, symbols, alternates)? Add a second sheet with the same rules: pick the
  code points, keep the order, keep the file names `U+XXXX.svg`. The prompts say how.

## 1. Sequence for the generator (paste into the contact-sheet prompt)

Read left to right, top to bottom, 16 per row. Each line is one row.

```
! " # $ % & ' ( ) * + , - . / 0
1 2 3 4 5 6 7 8 9 : ; < = > ? @
A B C D E F G H I J K L M N O P
Q R S T U V W X Y Z [ \ ] ^ _ `
a b c d e f g h i j k l m n o p
q r s t u v w x y z { | } ~ ¡ ¢
£ ¤ ¥ ¦ § ¨ © ª « ¬ ® ¯ ° ± ² ³
´ µ ¶ · ¸ ¹ º » ¼ ½ ¾ ¿ À Á Â Ã
Ä Å Æ Ç È É Ê Ë Ì Í Î Ï Ð Ñ Ò Ó
Ô Õ Ö × Ø Ù Ú Û Ü Ý Þ ß à á â ã
ä å æ ç è é ê ë ì í î ï ð ñ ò ó
ô õ ö ÷ ø ù ú û ü ý þ ÿ Œ œ Š š
Ž ž Ÿ ƒ ˆ ˜ – — ‘ ’ ‚ “ ” „ † ‡
• … ‰ ‹ › € ™ − ≠ ≤ ≥ ≈ ∞ fi fl
```

## 2. The same list as code points (for checking, or for a generator that prefers them)

Row 1: U+0021 U+0022 U+0023 U+0024 U+0025 U+0026 U+0027 U+0028 U+0029 U+002A U+002B U+002C U+002D U+002E U+002F U+0030
Row 2: U+0031 U+0032 U+0033 U+0034 U+0035 U+0036 U+0037 U+0038 U+0039 U+003A U+003B U+003C U+003D U+003E U+003F U+0040
Row 3: U+0041 U+0042 U+0043 U+0044 U+0045 U+0046 U+0047 U+0048 U+0049 U+004A U+004B U+004C U+004D U+004E U+004F U+0050
Row 4: U+0051 U+0052 U+0053 U+0054 U+0055 U+0056 U+0057 U+0058 U+0059 U+005A U+005B U+005C U+005D U+005E U+005F U+0060
Row 5: U+0061 U+0062 U+0063 U+0064 U+0065 U+0066 U+0067 U+0068 U+0069 U+006A U+006B U+006C U+006D U+006E U+006F U+0070
Row 6: U+0071 U+0072 U+0073 U+0074 U+0075 U+0076 U+0077 U+0078 U+0079 U+007A U+007B U+007C U+007D U+007E U+00A1 U+00A2
Row 7: U+00A3 U+00A4 U+00A5 U+00A6 U+00A7 U+00A8 U+00A9 U+00AA U+00AB U+00AC U+00AE U+00AF U+00B0 U+00B1 U+00B2 U+00B3
Row 8: U+00B4 U+00B5 U+00B6 U+00B7 U+00B8 U+00B9 U+00BA U+00BB U+00BC U+00BD U+00BE U+00BF U+00C0 U+00C1 U+00C2 U+00C3
Row 9: U+00C4 U+00C5 U+00C6 U+00C7 U+00C8 U+00C9 U+00CA U+00CB U+00CC U+00CD U+00CE U+00CF U+00D0 U+00D1 U+00D2 U+00D3
Row 10: U+00D4 U+00D5 U+00D6 U+00D7 U+00D8 U+00D9 U+00DA U+00DB U+00DC U+00DD U+00DE U+00DF U+00E0 U+00E1 U+00E2 U+00E3
Row 11: U+00E4 U+00E5 U+00E6 U+00E7 U+00E8 U+00E9 U+00EA U+00EB U+00EC U+00ED U+00EE U+00EF U+00F0 U+00F1 U+00F2 U+00F3
Row 12: U+00F4 U+00F5 U+00F6 U+00F7 U+00F8 U+00F9 U+00FA U+00FB U+00FC U+00FD U+00FE U+00FF U+0152 U+0153 U+0160 U+0161
Row 13: U+017D U+017E U+0178 U+0192 U+02C6 U+02DC U+2013 U+2014 U+2018 U+2019 U+201A U+201C U+201D U+201E U+2020 U+2021
Row 14: U+2022 U+2026 U+2030 U+2039 U+203A U+20AC U+2122 U+2212 U+2260 U+2264 U+2265 U+2248 U+221E U+0066+U+0069 U+0066+U+006C

## 3. Table: position, character, file name

`Row` and `Col` start at 1. The tracing prompt uses this table to name each glyph.

| # | Row | Col | Glyph | Code point | File name | Unicode name | Group |
|--:|--:|--:|:--:|---|---|---|---|
| 1 | 1 | 1 | ! | U+0021 | `U+0021.svg` | Exclamation Mark | Basic Latin (ASCII) |
| 2 | 1 | 2 | " | U+0022 | `U+0022.svg` | Quotation Mark | Basic Latin (ASCII) |
| 3 | 1 | 3 | # | U+0023 | `U+0023.svg` | Number Sign | Basic Latin (ASCII) |
| 4 | 1 | 4 | $ | U+0024 | `U+0024.svg` | Dollar Sign | Basic Latin (ASCII) |
| 5 | 1 | 5 | % | U+0025 | `U+0025.svg` | Percent Sign | Basic Latin (ASCII) |
| 6 | 1 | 6 | & | U+0026 | `U+0026.svg` | Ampersand | Basic Latin (ASCII) |
| 7 | 1 | 7 | ' | U+0027 | `U+0027.svg` | Apostrophe | Basic Latin (ASCII) |
| 8 | 1 | 8 | ( | U+0028 | `U+0028.svg` | Left Parenthesis | Basic Latin (ASCII) |
| 9 | 1 | 9 | ) | U+0029 | `U+0029.svg` | Right Parenthesis | Basic Latin (ASCII) |
| 10 | 1 | 10 | * | U+002A | `U+002A.svg` | Asterisk | Basic Latin (ASCII) |
| 11 | 1 | 11 | + | U+002B | `U+002B.svg` | Plus Sign | Basic Latin (ASCII) |
| 12 | 1 | 12 | , | U+002C | `U+002C.svg` | Comma | Basic Latin (ASCII) |
| 13 | 1 | 13 | - | U+002D | `U+002D.svg` | Hyphen-Minus | Basic Latin (ASCII) |
| 14 | 1 | 14 | . | U+002E | `U+002E.svg` | Full Stop | Basic Latin (ASCII) |
| 15 | 1 | 15 | / | U+002F | `U+002F.svg` | Solidus | Basic Latin (ASCII) |
| 16 | 1 | 16 | 0 | U+0030 | `U+0030.svg` | Digit Zero | Basic Latin (ASCII) |
| 17 | 2 | 1 | 1 | U+0031 | `U+0031.svg` | Digit One | Basic Latin (ASCII) |
| 18 | 2 | 2 | 2 | U+0032 | `U+0032.svg` | Digit Two | Basic Latin (ASCII) |
| 19 | 2 | 3 | 3 | U+0033 | `U+0033.svg` | Digit Three | Basic Latin (ASCII) |
| 20 | 2 | 4 | 4 | U+0034 | `U+0034.svg` | Digit Four | Basic Latin (ASCII) |
| 21 | 2 | 5 | 5 | U+0035 | `U+0035.svg` | Digit Five | Basic Latin (ASCII) |
| 22 | 2 | 6 | 6 | U+0036 | `U+0036.svg` | Digit Six | Basic Latin (ASCII) |
| 23 | 2 | 7 | 7 | U+0037 | `U+0037.svg` | Digit Seven | Basic Latin (ASCII) |
| 24 | 2 | 8 | 8 | U+0038 | `U+0038.svg` | Digit Eight | Basic Latin (ASCII) |
| 25 | 2 | 9 | 9 | U+0039 | `U+0039.svg` | Digit Nine | Basic Latin (ASCII) |
| 26 | 2 | 10 | : | U+003A | `U+003A.svg` | Colon | Basic Latin (ASCII) |
| 27 | 2 | 11 | ; | U+003B | `U+003B.svg` | Semicolon | Basic Latin (ASCII) |
| 28 | 2 | 12 | < | U+003C | `U+003C.svg` | Less-Than Sign | Basic Latin (ASCII) |
| 29 | 2 | 13 | = | U+003D | `U+003D.svg` | Equals Sign | Basic Latin (ASCII) |
| 30 | 2 | 14 | > | U+003E | `U+003E.svg` | Greater-Than Sign | Basic Latin (ASCII) |
| 31 | 2 | 15 | ? | U+003F | `U+003F.svg` | Question Mark | Basic Latin (ASCII) |
| 32 | 2 | 16 | @ | U+0040 | `U+0040.svg` | Commercial At | Basic Latin (ASCII) |
| 33 | 3 | 1 | A | U+0041 | `U+0041.svg` | Latin Capital Letter A | Basic Latin (ASCII) |
| 34 | 3 | 2 | B | U+0042 | `U+0042.svg` | Latin Capital Letter B | Basic Latin (ASCII) |
| 35 | 3 | 3 | C | U+0043 | `U+0043.svg` | Latin Capital Letter C | Basic Latin (ASCII) |
| 36 | 3 | 4 | D | U+0044 | `U+0044.svg` | Latin Capital Letter D | Basic Latin (ASCII) |
| 37 | 3 | 5 | E | U+0045 | `U+0045.svg` | Latin Capital Letter E | Basic Latin (ASCII) |
| 38 | 3 | 6 | F | U+0046 | `U+0046.svg` | Latin Capital Letter F | Basic Latin (ASCII) |
| 39 | 3 | 7 | G | U+0047 | `U+0047.svg` | Latin Capital Letter G | Basic Latin (ASCII) |
| 40 | 3 | 8 | H | U+0048 | `U+0048.svg` | Latin Capital Letter H | Basic Latin (ASCII) |
| 41 | 3 | 9 | I | U+0049 | `U+0049.svg` | Latin Capital Letter I | Basic Latin (ASCII) |
| 42 | 3 | 10 | J | U+004A | `U+004A.svg` | Latin Capital Letter J | Basic Latin (ASCII) |
| 43 | 3 | 11 | K | U+004B | `U+004B.svg` | Latin Capital Letter K | Basic Latin (ASCII) |
| 44 | 3 | 12 | L | U+004C | `U+004C.svg` | Latin Capital Letter L | Basic Latin (ASCII) |
| 45 | 3 | 13 | M | U+004D | `U+004D.svg` | Latin Capital Letter M | Basic Latin (ASCII) |
| 46 | 3 | 14 | N | U+004E | `U+004E.svg` | Latin Capital Letter N | Basic Latin (ASCII) |
| 47 | 3 | 15 | O | U+004F | `U+004F.svg` | Latin Capital Letter O | Basic Latin (ASCII) |
| 48 | 3 | 16 | P | U+0050 | `U+0050.svg` | Latin Capital Letter P | Basic Latin (ASCII) |
| 49 | 4 | 1 | Q | U+0051 | `U+0051.svg` | Latin Capital Letter Q | Basic Latin (ASCII) |
| 50 | 4 | 2 | R | U+0052 | `U+0052.svg` | Latin Capital Letter R | Basic Latin (ASCII) |
| 51 | 4 | 3 | S | U+0053 | `U+0053.svg` | Latin Capital Letter S | Basic Latin (ASCII) |
| 52 | 4 | 4 | T | U+0054 | `U+0054.svg` | Latin Capital Letter T | Basic Latin (ASCII) |
| 53 | 4 | 5 | U | U+0055 | `U+0055.svg` | Latin Capital Letter U | Basic Latin (ASCII) |
| 54 | 4 | 6 | V | U+0056 | `U+0056.svg` | Latin Capital Letter V | Basic Latin (ASCII) |
| 55 | 4 | 7 | W | U+0057 | `U+0057.svg` | Latin Capital Letter W | Basic Latin (ASCII) |
| 56 | 4 | 8 | X | U+0058 | `U+0058.svg` | Latin Capital Letter X | Basic Latin (ASCII) |
| 57 | 4 | 9 | Y | U+0059 | `U+0059.svg` | Latin Capital Letter Y | Basic Latin (ASCII) |
| 58 | 4 | 10 | Z | U+005A | `U+005A.svg` | Latin Capital Letter Z | Basic Latin (ASCII) |
| 59 | 4 | 11 | [ | U+005B | `U+005B.svg` | Left Square Bracket | Basic Latin (ASCII) |
| 60 | 4 | 12 | \ | U+005C | `U+005C.svg` | Reverse Solidus | Basic Latin (ASCII) |
| 61 | 4 | 13 | ] | U+005D | `U+005D.svg` | Right Square Bracket | Basic Latin (ASCII) |
| 62 | 4 | 14 | ^ | U+005E | `U+005E.svg` | Circumflex Accent | Basic Latin (ASCII) |
| 63 | 4 | 15 | _ | U+005F | `U+005F.svg` | Low Line | Basic Latin (ASCII) |
| 64 | 4 | 16 | ` | U+0060 | `U+0060.svg` | Grave Accent | Basic Latin (ASCII) |
| 65 | 5 | 1 | a | U+0061 | `U+0061.svg` | Latin Small Letter A | Basic Latin (ASCII) |
| 66 | 5 | 2 | b | U+0062 | `U+0062.svg` | Latin Small Letter B | Basic Latin (ASCII) |
| 67 | 5 | 3 | c | U+0063 | `U+0063.svg` | Latin Small Letter C | Basic Latin (ASCII) |
| 68 | 5 | 4 | d | U+0064 | `U+0064.svg` | Latin Small Letter D | Basic Latin (ASCII) |
| 69 | 5 | 5 | e | U+0065 | `U+0065.svg` | Latin Small Letter E | Basic Latin (ASCII) |
| 70 | 5 | 6 | f | U+0066 | `U+0066.svg` | Latin Small Letter F | Basic Latin (ASCII) |
| 71 | 5 | 7 | g | U+0067 | `U+0067.svg` | Latin Small Letter G | Basic Latin (ASCII) |
| 72 | 5 | 8 | h | U+0068 | `U+0068.svg` | Latin Small Letter H | Basic Latin (ASCII) |
| 73 | 5 | 9 | i | U+0069 | `U+0069.svg` | Latin Small Letter I | Basic Latin (ASCII) |
| 74 | 5 | 10 | j | U+006A | `U+006A.svg` | Latin Small Letter J | Basic Latin (ASCII) |
| 75 | 5 | 11 | k | U+006B | `U+006B.svg` | Latin Small Letter K | Basic Latin (ASCII) |
| 76 | 5 | 12 | l | U+006C | `U+006C.svg` | Latin Small Letter L | Basic Latin (ASCII) |
| 77 | 5 | 13 | m | U+006D | `U+006D.svg` | Latin Small Letter M | Basic Latin (ASCII) |
| 78 | 5 | 14 | n | U+006E | `U+006E.svg` | Latin Small Letter N | Basic Latin (ASCII) |
| 79 | 5 | 15 | o | U+006F | `U+006F.svg` | Latin Small Letter O | Basic Latin (ASCII) |
| 80 | 5 | 16 | p | U+0070 | `U+0070.svg` | Latin Small Letter P | Basic Latin (ASCII) |
| 81 | 6 | 1 | q | U+0071 | `U+0071.svg` | Latin Small Letter Q | Basic Latin (ASCII) |
| 82 | 6 | 2 | r | U+0072 | `U+0072.svg` | Latin Small Letter R | Basic Latin (ASCII) |
| 83 | 6 | 3 | s | U+0073 | `U+0073.svg` | Latin Small Letter S | Basic Latin (ASCII) |
| 84 | 6 | 4 | t | U+0074 | `U+0074.svg` | Latin Small Letter T | Basic Latin (ASCII) |
| 85 | 6 | 5 | u | U+0075 | `U+0075.svg` | Latin Small Letter U | Basic Latin (ASCII) |
| 86 | 6 | 6 | v | U+0076 | `U+0076.svg` | Latin Small Letter V | Basic Latin (ASCII) |
| 87 | 6 | 7 | w | U+0077 | `U+0077.svg` | Latin Small Letter W | Basic Latin (ASCII) |
| 88 | 6 | 8 | x | U+0078 | `U+0078.svg` | Latin Small Letter X | Basic Latin (ASCII) |
| 89 | 6 | 9 | y | U+0079 | `U+0079.svg` | Latin Small Letter Y | Basic Latin (ASCII) |
| 90 | 6 | 10 | z | U+007A | `U+007A.svg` | Latin Small Letter Z | Basic Latin (ASCII) |
| 91 | 6 | 11 | { | U+007B | `U+007B.svg` | Left Curly Bracket | Basic Latin (ASCII) |
| 92 | 6 | 12 | \| | U+007C | `U+007C.svg` | Vertical Line | Basic Latin (ASCII) |
| 93 | 6 | 13 | } | U+007D | `U+007D.svg` | Right Curly Bracket | Basic Latin (ASCII) |
| 94 | 6 | 14 | ~ | U+007E | `U+007E.svg` | Tilde | Basic Latin (ASCII) |
| 95 | 6 | 15 | ¡ | U+00A1 | `U+00A1.svg` | Inverted Exclamation Mark | Latin-1 Supplement |
| 96 | 6 | 16 | ¢ | U+00A2 | `U+00A2.svg` | Cent Sign | Latin-1 Supplement |
| 97 | 7 | 1 | £ | U+00A3 | `U+00A3.svg` | Pound Sign | Latin-1 Supplement |
| 98 | 7 | 2 | ¤ | U+00A4 | `U+00A4.svg` | Currency Sign | Latin-1 Supplement |
| 99 | 7 | 3 | ¥ | U+00A5 | `U+00A5.svg` | Yen Sign | Latin-1 Supplement |
| 100 | 7 | 4 | ¦ | U+00A6 | `U+00A6.svg` | Broken Bar | Latin-1 Supplement |
| 101 | 7 | 5 | § | U+00A7 | `U+00A7.svg` | Section Sign | Latin-1 Supplement |
| 102 | 7 | 6 | ¨ | U+00A8 | `U+00A8.svg` | Diaeresis | Latin-1 Supplement |
| 103 | 7 | 7 | © | U+00A9 | `U+00A9.svg` | Copyright Sign | Latin-1 Supplement |
| 104 | 7 | 8 | ª | U+00AA | `U+00AA.svg` | Feminine Ordinal Indicator | Latin-1 Supplement |
| 105 | 7 | 9 | « | U+00AB | `U+00AB.svg` | Left-Pointing Double Angle Quotation Mark | Latin-1 Supplement |
| 106 | 7 | 10 | ¬ | U+00AC | `U+00AC.svg` | Not Sign | Latin-1 Supplement |
| 107 | 7 | 11 | ® | U+00AE | `U+00AE.svg` | Registered Sign | Latin-1 Supplement |
| 108 | 7 | 12 | ¯ | U+00AF | `U+00AF.svg` | Macron | Latin-1 Supplement |
| 109 | 7 | 13 | ° | U+00B0 | `U+00B0.svg` | Degree Sign | Latin-1 Supplement |
| 110 | 7 | 14 | ± | U+00B1 | `U+00B1.svg` | Plus-Minus Sign | Latin-1 Supplement |
| 111 | 7 | 15 | ² | U+00B2 | `U+00B2.svg` | Superscript Two | Latin-1 Supplement |
| 112 | 7 | 16 | ³ | U+00B3 | `U+00B3.svg` | Superscript Three | Latin-1 Supplement |
| 113 | 8 | 1 | ´ | U+00B4 | `U+00B4.svg` | Acute Accent | Latin-1 Supplement |
| 114 | 8 | 2 | µ | U+00B5 | `U+00B5.svg` | Micro Sign | Latin-1 Supplement |
| 115 | 8 | 3 | ¶ | U+00B6 | `U+00B6.svg` | Pilcrow Sign | Latin-1 Supplement |
| 116 | 8 | 4 | · | U+00B7 | `U+00B7.svg` | Middle Dot | Latin-1 Supplement |
| 117 | 8 | 5 | ¸ | U+00B8 | `U+00B8.svg` | Cedilla | Latin-1 Supplement |
| 118 | 8 | 6 | ¹ | U+00B9 | `U+00B9.svg` | Superscript One | Latin-1 Supplement |
| 119 | 8 | 7 | º | U+00BA | `U+00BA.svg` | Masculine Ordinal Indicator | Latin-1 Supplement |
| 120 | 8 | 8 | » | U+00BB | `U+00BB.svg` | Right-Pointing Double Angle Quotation Mark | Latin-1 Supplement |
| 121 | 8 | 9 | ¼ | U+00BC | `U+00BC.svg` | Vulgar Fraction One Quarter | Latin-1 Supplement |
| 122 | 8 | 10 | ½ | U+00BD | `U+00BD.svg` | Vulgar Fraction One Half | Latin-1 Supplement |
| 123 | 8 | 11 | ¾ | U+00BE | `U+00BE.svg` | Vulgar Fraction Three Quarters | Latin-1 Supplement |
| 124 | 8 | 12 | ¿ | U+00BF | `U+00BF.svg` | Inverted Question Mark | Latin-1 Supplement |
| 125 | 8 | 13 | À | U+00C0 | `U+00C0.svg` | Latin Capital Letter A With Grave | Latin-1 Supplement |
| 126 | 8 | 14 | Á | U+00C1 | `U+00C1.svg` | Latin Capital Letter A With Acute | Latin-1 Supplement |
| 127 | 8 | 15 | Â | U+00C2 | `U+00C2.svg` | Latin Capital Letter A With Circumflex | Latin-1 Supplement |
| 128 | 8 | 16 | Ã | U+00C3 | `U+00C3.svg` | Latin Capital Letter A With Tilde | Latin-1 Supplement |
| 129 | 9 | 1 | Ä | U+00C4 | `U+00C4.svg` | Latin Capital Letter A With Diaeresis | Latin-1 Supplement |
| 130 | 9 | 2 | Å | U+00C5 | `U+00C5.svg` | Latin Capital Letter A With Ring Above | Latin-1 Supplement |
| 131 | 9 | 3 | Æ | U+00C6 | `U+00C6.svg` | Latin Capital Letter Ae | Latin-1 Supplement |
| 132 | 9 | 4 | Ç | U+00C7 | `U+00C7.svg` | Latin Capital Letter C With Cedilla | Latin-1 Supplement |
| 133 | 9 | 5 | È | U+00C8 | `U+00C8.svg` | Latin Capital Letter E With Grave | Latin-1 Supplement |
| 134 | 9 | 6 | É | U+00C9 | `U+00C9.svg` | Latin Capital Letter E With Acute | Latin-1 Supplement |
| 135 | 9 | 7 | Ê | U+00CA | `U+00CA.svg` | Latin Capital Letter E With Circumflex | Latin-1 Supplement |
| 136 | 9 | 8 | Ë | U+00CB | `U+00CB.svg` | Latin Capital Letter E With Diaeresis | Latin-1 Supplement |
| 137 | 9 | 9 | Ì | U+00CC | `U+00CC.svg` | Latin Capital Letter I With Grave | Latin-1 Supplement |
| 138 | 9 | 10 | Í | U+00CD | `U+00CD.svg` | Latin Capital Letter I With Acute | Latin-1 Supplement |
| 139 | 9 | 11 | Î | U+00CE | `U+00CE.svg` | Latin Capital Letter I With Circumflex | Latin-1 Supplement |
| 140 | 9 | 12 | Ï | U+00CF | `U+00CF.svg` | Latin Capital Letter I With Diaeresis | Latin-1 Supplement |
| 141 | 9 | 13 | Ð | U+00D0 | `U+00D0.svg` | Latin Capital Letter Eth | Latin-1 Supplement |
| 142 | 9 | 14 | Ñ | U+00D1 | `U+00D1.svg` | Latin Capital Letter N With Tilde | Latin-1 Supplement |
| 143 | 9 | 15 | Ò | U+00D2 | `U+00D2.svg` | Latin Capital Letter O With Grave | Latin-1 Supplement |
| 144 | 9 | 16 | Ó | U+00D3 | `U+00D3.svg` | Latin Capital Letter O With Acute | Latin-1 Supplement |
| 145 | 10 | 1 | Ô | U+00D4 | `U+00D4.svg` | Latin Capital Letter O With Circumflex | Latin-1 Supplement |
| 146 | 10 | 2 | Õ | U+00D5 | `U+00D5.svg` | Latin Capital Letter O With Tilde | Latin-1 Supplement |
| 147 | 10 | 3 | Ö | U+00D6 | `U+00D6.svg` | Latin Capital Letter O With Diaeresis | Latin-1 Supplement |
| 148 | 10 | 4 | × | U+00D7 | `U+00D7.svg` | Multiplication Sign | Latin-1 Supplement |
| 149 | 10 | 5 | Ø | U+00D8 | `U+00D8.svg` | Latin Capital Letter O With Stroke | Latin-1 Supplement |
| 150 | 10 | 6 | Ù | U+00D9 | `U+00D9.svg` | Latin Capital Letter U With Grave | Latin-1 Supplement |
| 151 | 10 | 7 | Ú | U+00DA | `U+00DA.svg` | Latin Capital Letter U With Acute | Latin-1 Supplement |
| 152 | 10 | 8 | Û | U+00DB | `U+00DB.svg` | Latin Capital Letter U With Circumflex | Latin-1 Supplement |
| 153 | 10 | 9 | Ü | U+00DC | `U+00DC.svg` | Latin Capital Letter U With Diaeresis | Latin-1 Supplement |
| 154 | 10 | 10 | Ý | U+00DD | `U+00DD.svg` | Latin Capital Letter Y With Acute | Latin-1 Supplement |
| 155 | 10 | 11 | Þ | U+00DE | `U+00DE.svg` | Latin Capital Letter Thorn | Latin-1 Supplement |
| 156 | 10 | 12 | ß | U+00DF | `U+00DF.svg` | Latin Small Letter Sharp S | Latin-1 Supplement |
| 157 | 10 | 13 | à | U+00E0 | `U+00E0.svg` | Latin Small Letter A With Grave | Latin-1 Supplement |
| 158 | 10 | 14 | á | U+00E1 | `U+00E1.svg` | Latin Small Letter A With Acute | Latin-1 Supplement |
| 159 | 10 | 15 | â | U+00E2 | `U+00E2.svg` | Latin Small Letter A With Circumflex | Latin-1 Supplement |
| 160 | 10 | 16 | ã | U+00E3 | `U+00E3.svg` | Latin Small Letter A With Tilde | Latin-1 Supplement |
| 161 | 11 | 1 | ä | U+00E4 | `U+00E4.svg` | Latin Small Letter A With Diaeresis | Latin-1 Supplement |
| 162 | 11 | 2 | å | U+00E5 | `U+00E5.svg` | Latin Small Letter A With Ring Above | Latin-1 Supplement |
| 163 | 11 | 3 | æ | U+00E6 | `U+00E6.svg` | Latin Small Letter Ae | Latin-1 Supplement |
| 164 | 11 | 4 | ç | U+00E7 | `U+00E7.svg` | Latin Small Letter C With Cedilla | Latin-1 Supplement |
| 165 | 11 | 5 | è | U+00E8 | `U+00E8.svg` | Latin Small Letter E With Grave | Latin-1 Supplement |
| 166 | 11 | 6 | é | U+00E9 | `U+00E9.svg` | Latin Small Letter E With Acute | Latin-1 Supplement |
| 167 | 11 | 7 | ê | U+00EA | `U+00EA.svg` | Latin Small Letter E With Circumflex | Latin-1 Supplement |
| 168 | 11 | 8 | ë | U+00EB | `U+00EB.svg` | Latin Small Letter E With Diaeresis | Latin-1 Supplement |
| 169 | 11 | 9 | ì | U+00EC | `U+00EC.svg` | Latin Small Letter I With Grave | Latin-1 Supplement |
| 170 | 11 | 10 | í | U+00ED | `U+00ED.svg` | Latin Small Letter I With Acute | Latin-1 Supplement |
| 171 | 11 | 11 | î | U+00EE | `U+00EE.svg` | Latin Small Letter I With Circumflex | Latin-1 Supplement |
| 172 | 11 | 12 | ï | U+00EF | `U+00EF.svg` | Latin Small Letter I With Diaeresis | Latin-1 Supplement |
| 173 | 11 | 13 | ð | U+00F0 | `U+00F0.svg` | Latin Small Letter Eth | Latin-1 Supplement |
| 174 | 11 | 14 | ñ | U+00F1 | `U+00F1.svg` | Latin Small Letter N With Tilde | Latin-1 Supplement |
| 175 | 11 | 15 | ò | U+00F2 | `U+00F2.svg` | Latin Small Letter O With Grave | Latin-1 Supplement |
| 176 | 11 | 16 | ó | U+00F3 | `U+00F3.svg` | Latin Small Letter O With Acute | Latin-1 Supplement |
| 177 | 12 | 1 | ô | U+00F4 | `U+00F4.svg` | Latin Small Letter O With Circumflex | Latin-1 Supplement |
| 178 | 12 | 2 | õ | U+00F5 | `U+00F5.svg` | Latin Small Letter O With Tilde | Latin-1 Supplement |
| 179 | 12 | 3 | ö | U+00F6 | `U+00F6.svg` | Latin Small Letter O With Diaeresis | Latin-1 Supplement |
| 180 | 12 | 4 | ÷ | U+00F7 | `U+00F7.svg` | Division Sign | Latin-1 Supplement |
| 181 | 12 | 5 | ø | U+00F8 | `U+00F8.svg` | Latin Small Letter O With Stroke | Latin-1 Supplement |
| 182 | 12 | 6 | ù | U+00F9 | `U+00F9.svg` | Latin Small Letter U With Grave | Latin-1 Supplement |
| 183 | 12 | 7 | ú | U+00FA | `U+00FA.svg` | Latin Small Letter U With Acute | Latin-1 Supplement |
| 184 | 12 | 8 | û | U+00FB | `U+00FB.svg` | Latin Small Letter U With Circumflex | Latin-1 Supplement |
| 185 | 12 | 9 | ü | U+00FC | `U+00FC.svg` | Latin Small Letter U With Diaeresis | Latin-1 Supplement |
| 186 | 12 | 10 | ý | U+00FD | `U+00FD.svg` | Latin Small Letter Y With Acute | Latin-1 Supplement |
| 187 | 12 | 11 | þ | U+00FE | `U+00FE.svg` | Latin Small Letter Thorn | Latin-1 Supplement |
| 188 | 12 | 12 | ÿ | U+00FF | `U+00FF.svg` | Latin Small Letter Y With Diaeresis | Latin-1 Supplement |
| 189 | 12 | 13 | Œ | U+0152 | `U+0152.svg` | Latin Capital Ligature Oe | Windows-1252 extras and typographic punctuation |
| 190 | 12 | 14 | œ | U+0153 | `U+0153.svg` | Latin Small Ligature Oe | Windows-1252 extras and typographic punctuation |
| 191 | 12 | 15 | Š | U+0160 | `U+0160.svg` | Latin Capital Letter S With Caron | Windows-1252 extras and typographic punctuation |
| 192 | 12 | 16 | š | U+0161 | `U+0161.svg` | Latin Small Letter S With Caron | Windows-1252 extras and typographic punctuation |
| 193 | 13 | 1 | Ž | U+017D | `U+017D.svg` | Latin Capital Letter Z With Caron | Windows-1252 extras and typographic punctuation |
| 194 | 13 | 2 | ž | U+017E | `U+017E.svg` | Latin Small Letter Z With Caron | Windows-1252 extras and typographic punctuation |
| 195 | 13 | 3 | Ÿ | U+0178 | `U+0178.svg` | Latin Capital Letter Y With Diaeresis | Windows-1252 extras and typographic punctuation |
| 196 | 13 | 4 | ƒ | U+0192 | `U+0192.svg` | Latin Small Letter F With Hook | Windows-1252 extras and typographic punctuation |
| 197 | 13 | 5 | ˆ | U+02C6 | `U+02C6.svg` | Modifier Letter Circumflex Accent | Windows-1252 extras and typographic punctuation |
| 198 | 13 | 6 | ˜ | U+02DC | `U+02DC.svg` | Small Tilde | Windows-1252 extras and typographic punctuation |
| 199 | 13 | 7 | – | U+2013 | `U+2013.svg` | En Dash | Windows-1252 extras and typographic punctuation |
| 200 | 13 | 8 | — | U+2014 | `U+2014.svg` | Em Dash | Windows-1252 extras and typographic punctuation |
| 201 | 13 | 9 | ‘ | U+2018 | `U+2018.svg` | Left Single Quotation Mark | Windows-1252 extras and typographic punctuation |
| 202 | 13 | 10 | ’ | U+2019 | `U+2019.svg` | Right Single Quotation Mark | Windows-1252 extras and typographic punctuation |
| 203 | 13 | 11 | ‚ | U+201A | `U+201A.svg` | Single Low-9 Quotation Mark | Windows-1252 extras and typographic punctuation |
| 204 | 13 | 12 | “ | U+201C | `U+201C.svg` | Left Double Quotation Mark | Windows-1252 extras and typographic punctuation |
| 205 | 13 | 13 | ” | U+201D | `U+201D.svg` | Right Double Quotation Mark | Windows-1252 extras and typographic punctuation |
| 206 | 13 | 14 | „ | U+201E | `U+201E.svg` | Double Low-9 Quotation Mark | Windows-1252 extras and typographic punctuation |
| 207 | 13 | 15 | † | U+2020 | `U+2020.svg` | Dagger | Windows-1252 extras and typographic punctuation |
| 208 | 13 | 16 | ‡ | U+2021 | `U+2021.svg` | Double Dagger | Windows-1252 extras and typographic punctuation |
| 209 | 14 | 1 | • | U+2022 | `U+2022.svg` | Bullet | Windows-1252 extras and typographic punctuation |
| 210 | 14 | 2 | … | U+2026 | `U+2026.svg` | Horizontal Ellipsis | Windows-1252 extras and typographic punctuation |
| 211 | 14 | 3 | ‰ | U+2030 | `U+2030.svg` | Per Mille Sign | Windows-1252 extras and typographic punctuation |
| 212 | 14 | 4 | ‹ | U+2039 | `U+2039.svg` | Single Left-Pointing Angle Quotation Mark | Windows-1252 extras and typographic punctuation |
| 213 | 14 | 5 | › | U+203A | `U+203A.svg` | Single Right-Pointing Angle Quotation Mark | Windows-1252 extras and typographic punctuation |
| 214 | 14 | 6 | € | U+20AC | `U+20AC.svg` | Euro Sign | Windows-1252 extras and typographic punctuation |
| 215 | 14 | 7 | ™ | U+2122 | `U+2122.svg` | Trade Mark Sign | Windows-1252 extras and typographic punctuation |
| 216 | 14 | 8 | − | U+2212 | `U+2212.svg` | Minus Sign | Maths |
| 217 | 14 | 9 | ≠ | U+2260 | `U+2260.svg` | Not Equal To | Maths |
| 218 | 14 | 10 | ≤ | U+2264 | `U+2264.svg` | Less-Than Or Equal To | Maths |
| 219 | 14 | 11 | ≥ | U+2265 | `U+2265.svg` | Greater-Than Or Equal To | Maths |
| 220 | 14 | 12 | ≈ | U+2248 | `U+2248.svg` | Almost Equal To | Maths |
| 221 | 14 | 13 | ∞ | U+221E | `U+221E.svg` | Infinity | Maths |
| 222 | 14 | 14 | fi | U+0066 U+0069 | `f_i.svg` | Ligature fi | Ligatures |
| 223 | 14 | 15 | fl | U+0066 U+006C | `f_l.svg` | Ligature fl | Ligatures |

## 4. What each group is for

| Group | Glyphs | Why it is in a "complete" font |
|---|---|---|
| Basic Latin (ASCII) | 94 | Letters, digits, punctuation and symbols every text needs |
| Latin-1 Supplement | 94 | Western European accents and the symbols of ISO-8859-1 (¡ ¢ £ © ® ° ± × ÷ ß …) |
| Windows-1252 extras and typographic punctuation | 27 | Curly quotes, dashes, ellipsis, bullet, € ™, and the letters Œ œ Š š Ž ž Ÿ |
| Maths | 6 | Minus and the comparison signs a text font usually carries |
| Ligatures | 2 | fi and fl, so the f never collides with the dot of the i or the l |

## 5. Splitting into smaller sheets

Image generators tend to draw around 100 glyphs reliably and get less reliable beyond 150 to 200. If the full sheet comes back with wrong,
missing or malformed glyphs, split it. The split keeps the same order and the same file names, so only the row/col
mapping changes: the first sheet takes entries 1 to 94 (Basic Latin), the second 95 to 188 (Latin-1), the third the rest.
The contact-sheet prompt has a ready-made parameter for this.
