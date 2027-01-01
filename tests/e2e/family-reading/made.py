"""A comic of the open one's first pages: made.py <open comic> <its file>
<pages> <ComicInfo>. The same bytes each time."""
import sys
import zipfile

_, source, made, pages, info = sys.argv


def add(out, name, data):
    out.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), data)


with zipfile.ZipFile(source) as open_comic, zipfile.ZipFile(made, "w") as out:
    names = sorted(n for n in open_comic.namelist() if n.lower().endswith((".jpg", ".jpeg", ".png")))
    for at, name in enumerate(names[: int(pages)], 1):
        add(out, f"{at:03}.jpg", open_comic.read(name))
    add(out, "ComicInfo.xml", info)
