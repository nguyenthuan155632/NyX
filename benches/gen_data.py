import random, sys, os
B = sys.argv[1]; random.seed(7)
def write(name, target, line):
    n = 0
    with open(os.path.join(B, name), 'w', encoding='utf-8') as f:
        i = 0
        while n < target:
            s = line(i); f.write(s); n += len(s.encode()); i += 1
words = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua".split()
def ascii_line(i):
    s = f"{i:08d} " + " ".join(random.choice(words) for _ in range(14))
    return s[:100] + "\n"
def color_line(i):
    out = []
    for k in range(12):
        r, g, b = random.randrange(256), random.randrange(256), random.randrange(256)
        style = random.choice(["", "1;", "3;", "4;"])
        out.append(f"\x1b[{style}38;2;{r};{g};{b}m{random.choice(words)}\x1b[48;5;{random.randrange(256)}m \x1b[0m")
    return "".join(out) + "\n"
uni = ["tiếng việt", "xin chào", "日本語のテキスト", "한국어", "🚀🔥✨", "café naïve", "→ ⇒ ≠ ≤", "│├─┤┌┐└┘", "Ελληνικά", "русский"]
def uni_line(i):
    return " ".join(random.choice(uni) for _ in range(8)) + "\n"
def cursor_chunk(i):
    out = []
    for k in range(40):
        out.append(f"\x1b[{random.randrange(1,28)};{random.randrange(1,90)}H\x1b[{random.randrange(31,37)}m{random.choice(words)}")
    out.append("\x1b[2;1H\x1b[K\x1b[5S\x1b[3T")
    return "".join(out)
write("ascii.txt", 50_000_000, ascii_line)
write("color.txt", 30_000_000, color_line)
write("unicode.txt", 20_000_000, uni_line)
write("cursor.txt", 20_000_000, cursor_chunk)
with open(os.path.join(B, "seq.txt"), "w") as f:
    f.write("\n".join(str(i) for i in range(1, 2_000_001)) + "\n")
