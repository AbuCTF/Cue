# make.py : makes charts.pptx, a deck of an invented parcel company, with the kinds of charts that go wrong most easily. Nothing but Python is needed.
import os, zipfile
from xml.sax.saxutils import escape, quoteattr
here = os.path.dirname(os.path.abspath(__file__))
NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"'
P = 'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" ' + NS
C = 'xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" ' + NS
REL = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
rich = lambda t: f'<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>{escape(t)}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>'
pts = lambda v: ''.join(f'<c:pt idx="{i}"><c:v>{escape(str(x))}</c:v></c:pt>' for i, x in enumerate(v) if x is not None)
words = lambda v: f'<c:strRef><c:f>S!A1</c:f><c:strCache><c:ptCount val="{len(v)}"/>{pts(v)}</c:strCache></c:strRef>'
nums = lambda v, f: f'<c:numRef><c:f>S!A1</c:f><c:numCache><c:formatCode>{escape(f)}</c:formatCode><c:ptCount val="{len(v)}"/>{pts(v)}</c:numCache></c:numRef>'
def ser(i, name, cat, val, fmt='General', tags='cat val', extra=''):
    c, v = tags.split()
    return f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/>' + (f'<c:tx>{words([name])}</c:tx>' if name else '') + extra + (f'<c:{c}>{cat}</c:{c}>' if cat else '') + f'<c:{v}>{nums(val, fmt)}</c:{v}></c:ser>'
labels = lambda f: f'<c:dLbls><c:numFmt formatCode={quoteattr(f)} sourceLinked="0"/><c:showVal val="1"/></c:dLbls>'
def axes(cat='catAx', y='', fmt=None):
    f = f'<c:numFmt formatCode={quoteattr(fmt)} sourceLinked="0"/>' if fmt else ''
    return f'<c:{cat}><c:axId val="1"/><c:crossAx val="2"/></c:{cat}><c:valAx><c:axId val="2"/>{rich(y) if y else ""}{f}<c:crossAx val="1"/></c:valAx>'
def chart(title, plots, ax='', d1904=False):
    return HEAD + f'<c:chartSpace {C}><c:date1904 val="{int(d1904)}"/><c:chart>{rich(title)}<c:plotArea>{plots}{ax}</c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>'
bar = lambda s: f'<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{s}<c:axId val="1"/><c:axId val="2"/></c:barChart>'
line = lambda s: f'<c:lineChart><c:grouping val="standard"/>{s}<c:axId val="1"/><c:axId val="2"/></c:lineChart>'
levels = '<c:multiLvlStrRef><c:f>S!A1</c:f><c:multiLvlStrCache><c:ptCount val="4"/><c:lvl>' + pts(['Q3', 'Q4', 'Q1', 'Q2']) + '</c:lvl><c:lvl>' + pts(['2025', None, '2026', None]) + '</c:lvl></c:multiLvlStrCache></c:multiLvlStrRef>'
years = words(['2023', '2024', '2025'])
charts = [
    ('Parcels per year', chart('Parcels delivered', bar(ser(0, 'Bergen', years, [410, 455, 520]) + ser(1, 'Oslo', years, [380, 372, 401])), axes(y='In thousands'))),
    ('Punctuality', chart('Late parcels', line(ser(0, 'Late', nums([45658, 45689, 45717], 'mmm\\-yy'), [0.071, 0.058, 0.043], '0.0%')), axes('dateAx'))),
    ('Where the money comes from', chart('Revenue by customer, 2025', '<c:pieChart>' + ser(0, 'Share', words(['Shops', 'Offices', 'Homes & flats']), [0.52, 0.31, 0.17], '0%') + '</c:pieChart>')),
    ('Quarters', chart('Revenue by quarter', bar(ser(0, 'Revenue', levels, [4.2, 4.6, 4.9, 5.3])), axes(fmt='"€"0"m"'))),
    ('Gaps', chart('New vans', bar(ser(0, 'Bought', words(['2023', '2024', '2025']), [12, None, 9]) + ser(1, 'Leased', words(['2023', '2024', '2025']), [None, 7, 15])), axes())),
    ('Two ranges', chart('Price and distance', '<c:scatterChart>' + ser(0, 'Express', nums([10, 40], 'General'), [6, 11], '"€"0', 'xVal yVal') + ser(1, 'Standard', nums([15, 60], 'General'), [4, 9], '"€"0', 'xVal yVal') + '<c:axId val="1"/><c:axId val="2"/></c:scatterChart>', '<c:valAx><c:axId val="1"/>' + rich('Distance in km') + '<c:crossAx val="2"/></c:valAx><c:valAx><c:axId val="2"/><c:crossAx val="1"/></c:valAx>')),
    ('Made on a Mac', chart('Depots', bar(ser(0, 'Depots', nums([43830, 44196], 'yyyy'), [14, 17])), axes('dateAx'), True)),
    ('With its own labels', chart('Profit', bar(ser(0, 'Profit', years, [1.234, 1.51, 2.08], extra=labels('"€"0.0"m"'))), axes())),
    ('No names', chart('Nobody knows which year', bar(ser(0, '', '', [31, 44, 58])), axes())),
    # Two axes: the euros belong to one series and the percent to the other.
    ('Two axes', chart('Revenue and margin', bar(ser(0, 'Revenue', years, [4.2, 4.6, 5.1])) + line(ser(1, 'Margin', years, [0.08, 0.095, 0.112])).replace('val="1"', 'val="3"').replace('val="2"', 'val="4"'),
        axes(y='Revenue in millions', fmt='"€"0"m"') + axes(y='Margin after tax', fmt='0%').replace('axId val="1"', 'axId val="3"').replace('axId val="2"', 'axId val="4"'))),
    # Stored in full, shown in millions.
    ('In millions', chart('Investment', bar(ser(0, 'Spent', years, [4200000, 3950000, 12000000])), axes(y='In euros').replace('</c:valAx>', '<c:dispUnits><c:builtInUnit val="millions"/></c:dispUnits></c:valAx>'))),
    # A loss, shown in brackets. The unit stands only at the axis.
    ('A loss', chart('Result by year', bar(ser(0, 'Result', years, [-3.1, -0.4, 1.8], '0.0;(0.0)')), axes(y='€m'))),
    # Days stored as bare numbers, and the unit is in the name of the series.
    ('Bare days', chart('Orders and returns', line(ser(0, 'Orders (thousands)', nums([45658, 45689, 45717], 'General'), [31, 28, 36]) + ser(1, 'Returns, %', nums([45658, 45689, 45717], 'General'), [4.5, 5, 3.8])), axes('dateAx'))),
    ('Fraction or percent', chart('Staff who left', bar(ser(0, 'Share in %', years, [0.08, 0.11, 0.09])), axes())),
    # Whose unit is it? The staff keep their own format, and the bare numbers stay out.
    ('Whose unit', chart('Revenue (£m) and staff', bar(ser(0, 'Revenue', years, [4.2, 4.6, 5.1]) + ser(1, 'Staff', years, [120, 131, 140], '0" people"')), axes())),
    # A unit in the title over several series may belong to only one of them, and the names can't tell. 21 people are not £21m, nor 21%.
    ('Only one is money', chart('Revenue (£m)', bar(ser(0, 'Revenue', years, [4.2, 4.6, 5.1]) + ser(1, 'Staff', years, [21, 24, 30])), axes())),
    ('Only the staff are left', chart('Revenue (£m) and staff', bar(ser(0, 'Staff', years, [21, 24, 30])), axes())),
    ('One series', chart('Revenue (£m)', bar(ser(0, 'Revenue', years, [4.2, 4.6, 5.1])), axes())),
    ('Money and people', chart('Revenue and staff (£m)', bar(ser(0, 'Revenue', years, [4.2, 4.6, 5.1]) + ser(1, 'Staff', years, [21, 24, 30])), axes())),
    ('Percent and people', chart('Gross margin and headcount (%)', bar(ser(0, 'Gross margin', years, [61, 63, 66]) + ser(1, 'Headcount', years, [21, 24, 30])), axes())),
    ('Two amounts', chart('Revenue and costs (£m)', bar(ser(0, 'Revenue', years, [4.2, 4.6, 5.1]) + ser(1, 'Costs', years, [3.9, 4.05, 4.4])), axes())),
    # The same label twice. Nobody could say which quarter it is.
    ('Same label', chart('Orders', bar(ser(0, 'Orders', words(['Q1', 'Q2', 'Q1', 'Sum']), [310, 295, 342, 947])), axes())),
    # A bar without a fill holds up the one above it, and one series is switched off.
    ('Not on the chart', chart('Cost bridge', bar(ser(0, 'Holder', years, [0, 40, 55], extra='<c:spPr><a:noFill/></c:spPr>') + ser(1, 'Added cost', years, [40, 15, 9]) + '<c:extLst><c:ext uri="x" xmlns:c15="http://schemas.microsoft.com/office/drawing/2012/chart"><c15:filteredBarSeries>' + ser(2, 'Old plan', years, [1, 2, 3]).replace('c:ser>', 'c15:ser>') + '</c15:filteredBarSeries></c:ext></c:extLst>'), axes())),
]
shape = lambda i, t: f'<p:sp><p:nvSpPr><p:cNvPr id="{i}" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="en-US"/><a:t>{escape(t)}</a:t></a:r></a:p></p:txBody></p:sp>'
tree = lambda x: f'<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{x}</p:spTree></p:cSld>'
frame = '<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Chart"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="900000" y="1600000"/><a:ext cx="7200000" cy="4400000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId2"/></a:graphicData></a:graphic></p:graphicFrame>'
rels = lambda l: HEAD + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + ''.join(f'<Relationship Id="{i}" Type="{REL}{t}" Target="{f}"/>' for i, t, f in l) + '</Relationships>'
fill = '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'; ln = f'<a:ln>{fill}</a:ln>'; fx = '<a:effectStyle><a:effectLst/></a:effectStyle>'
colors = ''.join(f'<a:{n}><a:srgbClr val="{v}"/></a:{n}>' for n, v in zip('dk1 lt1 dk2 lt2 accent1 accent2 accent3 accent4 accent5 accent6 hlink folHlink'.split(), '000000 FFFFFF 333333 EEEEEE 336699 993333 339966 996633 663399 339999 0000FF 800080'.split()))
font = '<a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface=""/>'
theme = HEAD + f'<a:theme {NS} name="Plain"><a:themeElements><a:clrScheme name="Plain">{colors}</a:clrScheme><a:fontScheme name="Plain"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Plain"><a:fillStyleLst>{fill*3}</a:fillStyleLst><a:lnStyleLst>{ln*3}</a:lnStyleLst><a:effectStyleLst>{fx*3}</a:effectStyleLst><a:bgFillStyleLst>{fill*3}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>'
n = len(charts); M = 'application/vnd.openxmlformats-officedocument.'
files = {
    '[Content_Types].xml': HEAD + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>' + ''.join(f'<Override PartName="{p}" ContentType="{M}{t}+xml"/>' for p, t in [('/ppt/presentation.xml', 'presentationml.presentation.main'), ('/ppt/slideMasters/slideMaster1.xml', 'presentationml.slideMaster'), ('/ppt/slideLayouts/slideLayout1.xml', 'presentationml.slideLayout'), ('/ppt/theme/theme1.xml', 'theme')] + [(f'/ppt/slides/slide{i}.xml', 'presentationml.slide') for i in range(1, n + 1)] + [(f'/ppt/charts/chart{i}.xml', 'drawingml.chart') for i in range(1, n + 1)]) + '</Types>',
    '_rels/.rels': rels([('rId1', 'officeDocument', 'ppt/presentation.xml')]),
    'ppt/presentation.xml': HEAD + f'<p:presentation {P}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId100"/></p:sldMasterIdLst><p:sldIdLst>' + ''.join(f'<p:sldId id="{255 + i}" r:id="rId{i}"/>' for i in range(1, n + 1)) + '</p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>',
    'ppt/_rels/presentation.xml.rels': rels([(f'rId{i}', 'slide', f'slides/slide{i}.xml') for i in range(1, n + 1)] + [('rId100', 'slideMaster', 'slideMasters/slideMaster1.xml'), ('rId101', 'theme', 'theme/theme1.xml')]),
    'ppt/slideMasters/slideMaster1.xml': HEAD + f'<p:sldMaster {P}>{tree("")}<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst></p:sldMaster>',
    'ppt/slideMasters/_rels/slideMaster1.xml.rels': rels([('rId1', 'slideLayout', '../slideLayouts/slideLayout1.xml'), ('rId2', 'theme', '../theme/theme1.xml')]),
    'ppt/slideLayouts/slideLayout1.xml': HEAD + f'<p:sldLayout {P} type="titleOnly">{tree(shape(2, "Title"))}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>',
    'ppt/slideLayouts/_rels/slideLayout1.xml.rels': rels([('rId1', 'slideMaster', '../slideMasters/slideMaster1.xml')]),
    'ppt/theme/theme1.xml': theme,
}
for i, (title, xml) in enumerate(charts, 1):
    files[f'ppt/slides/slide{i}.xml'] = HEAD + f'<p:sld {P}>{tree(shape(2, title) + frame)}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>'
    files[f'ppt/slides/_rels/slide{i}.xml.rels'] = rels([('rId1', 'slideLayout', '../slideLayouts/slideLayout1.xml'), ('rId2', 'chart', f'../charts/chart{i}.xml')])
    files[f'ppt/charts/chart{i}.xml'] = xml
with zipfile.ZipFile(os.path.join(here, 'charts.pptx'), 'w', zipfile.ZIP_STORED) as z:
    for name, body in files.items():
        z.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), body.encode())
