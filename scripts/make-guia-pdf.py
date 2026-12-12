"""Genera el PDF corporativo de la guia de Windows desde el Markdown.

convierte el subconjunto usado por docs/GUIA-WINDOWS.md (titulos,
parrafos, listas, tablas e imagenes) a un PDF A4 con ReportLab.
Uso: python scripts/make-guia-pdf.py [--md docs/GUIA-WINDOWS.md] --out RUTA.pdf
"""
import argparse
import re
import sys
from pathlib import Path
from xml.sax.saxutils import escape

from reportlab.lib import colors
from reportlab.lib.enums import TA_LEFT
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.lib.units import mm
from reportlab.platypus import (
    Image,
    ListFlowable,
    ListItem,
    PageBreak,
    Paragraph,
    SimpleDocTemplate,
    Spacer,
    Table,
    TableStyle,
)

DARK = colors.HexColor("#121417")
CARD = colors.HexColor("#1A1D22")
LINE = colors.HexColor("#D6DAE0")
MUTED = colors.HexColor("#4A5058")
ACCENT = colors.HexColor("#2F6FDE")


def inline(text):
    text = escape(text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", text)
    text = re.sub(r"`([^`]+)`", r'<font face="Courier">\1</font>', text)
    text = re.sub(
        r"\[([^\]]+)\]\(([^)]+)\)", r'<link href="\2" color="#2F6FDE">\1</link>', text
    )
    return text


def styles():
    return {
        "title": ParagraphStyle(
            "title", fontName="Helvetica-Bold", fontSize=24, leading=30, textColor=DARK,
            spaceAfter=10,
        ),
        "h2": ParagraphStyle(
            "h2", fontName="Helvetica-Bold", fontSize=15, leading=19, textColor=DARK,
            spaceBefore=14, spaceAfter=6,
        ),
        "h3": ParagraphStyle(
            "h3", fontName="Helvetica-Bold", fontSize=12.5, leading=16, textColor=DARK,
            spaceBefore=10, spaceAfter=4,
        ),
        "body": ParagraphStyle(
            "body", fontName="Helvetica", fontSize=10.5, leading=15, textColor=DARK,
            alignment=TA_LEFT, spaceAfter=6,
        ),
        "cell": ParagraphStyle(
            "cell", fontName="Helvetica", fontSize=9.5, leading=13, textColor=DARK
        ),
        "cellH": ParagraphStyle(
            "cellH", fontName="Helvetica-Bold", fontSize=9.5, leading=13,
            textColor=colors.white,
        ),
    }


def resolve_image(md_path, rel):
    for base in (md_path.parent, md_path.parent.parent):
        cand = (base / rel).resolve()
        if cand.is_file():
            return cand
    return None


def build_story(md_path, st):
    lines = md_path.read_text(encoding="utf-8").splitlines()
    story = []
    paragraph = []
    table_rows = []
    bullets = []

    def flush_paragraph():
        if paragraph:
            text = " ".join(paragraph).strip()
            paragraph.clear()
            if text:
                story.append(Paragraph(inline(text), st["body"]))

    def flush_bullets():
        if bullets:
            items = [ListItem(Paragraph(inline(b), st["body"])) for b in bullets]
            bullets.clear()
            story.append(
                ListFlowable(items, bulletType="bullet", start="-", leftIndent=14)
            )
            story.append(Spacer(1, 4))

    def flush_table():
        if not table_rows:
            return
        parsed = []
        for row in table_rows:
            cells = [c.strip() for c in row.strip().strip("|").split("|")]
            if all(set(c) <= set("-: ") for c in cells):
                continue
            parsed.append(cells)
        table_rows.clear()
        if not parsed:
            return
        ncols = max(len(r) for r in parsed)
        width = 486.0
        colw = [width / ncols] * ncols
        data = []
        for ri, row in enumerate(parsed):
            style = st["cellH"] if ri == 0 else st["cell"]
            data.append(
                [Paragraph(inline(c), style) for c in row + [""] * (ncols - len(row))]
            )
        tbl = Table(data, colWidths=colw, repeatRows=1)
        tbl.setStyle(
            TableStyle(
                [
                    ("BACKGROUND", (0, 0), (-1, 0), CARD),
                    ("GRID", (0, 0), (-1, -1), 0.5, LINE),
                    ("VALIGN", (0, 0), (-1, -1), "TOP"),
                    ("LEFTPADDING", (0, 0), (-1, -1), 6),
                    ("RIGHTPADDING", (0, 0), (-1, -1), 6),
                    ("TOPPADDING", (0, 0), (-1, -1), 4),
                    ("BOTTOMPADDING", (0, 0), (-1, -1), 4),
                ]
            )
        )
        story.append(tbl)
        story.append(Spacer(1, 8))

    for raw in lines:
        line = raw.rstrip()
        stripped = line.strip()
        if stripped.startswith("|"):
            flush_paragraph()
            flush_bullets()
            table_rows.append(line)
            continue
        flush_table()
        if not stripped:
            flush_paragraph()
            flush_bullets()
            continue
        m_img = re.match(r"!\[([^\]]*)\]\(([^)]+)\)", stripped)
        if m_img:
            flush_paragraph()
            flush_bullets()
            img_path = resolve_image(md_path, m_img.group(2))
            if img_path:
                img = Image(str(img_path), width=470, height=1)
                ratio = img.imageHeight / img.imageWidth
                img.imageHeight = 470 * ratio
                img.hAlign = "CENTER"
                story.append(img)
                story.append(Spacer(1, 4))
            continue
        if stripped.startswith("## "):
            flush_paragraph()
            flush_bullets()
            story.append(Paragraph(inline(stripped[3:]), st["h2"]))
        elif stripped.startswith("# "):
            flush_paragraph()
            flush_bullets()
            story.append(Paragraph(inline(stripped[2:]), st["title"]))
        elif stripped.startswith("### "):
            flush_paragraph()
            flush_bullets()
            story.append(Paragraph(inline(stripped[4:]), st["h3"]))
        elif stripped.startswith("- "):
            flush_paragraph()
            bullets.append(stripped[2:])
        else:
            flush_bullets()
            paragraph.append(stripped)
    flush_paragraph()
    flush_bullets()
    flush_table()
    return story


def footer(canvas, doc):
    canvas.saveState()
    canvas.setStrokeColor(LINE)
    canvas.setLineWidth(0.5)
    canvas.line(doc.leftMargin, doc.bottomMargin - 8, A4[0] - doc.rightMargin, doc.bottomMargin - 8)
    canvas.setFont("Helvetica", 8)
    canvas.setFillColor(MUTED)
    canvas.drawString(doc.leftMargin, doc.bottomMargin - 22, "Aura - Guia de Windows")
    canvas.drawRightString(A4[0] - doc.rightMargin, doc.bottomMargin - 22, str(doc.page))
    canvas.restoreState()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--md", default="docs/GUIA-WINDOWS.md")
    parser.add_argument("--out", required=True)
    args = parser.parse_args()
    md_path = Path(args.md).resolve()
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    st = styles()
    doc = SimpleDocTemplate(
        str(out), pagesize=A4, leftMargin=54, rightMargin=54, topMargin=54, bottomMargin=64,
        title="Aura - Guia de Windows", author="Aura",
    )
    doc.build(build_story(md_path, st), onFirstPage=footer, onLaterPages=footer)
    print("OK", out, out.stat().st_size)


if __name__ == "__main__":
    main()