// Minutes report. Data comes from /data.json (see report/minutes.rs).
// Every value from the data is inserted as text, never evaluated as markup.

#let d = json("/data.json")

#let accent = rgb("#3155f2")
#let ink = rgb("#18181d")
#let muted = rgb("#5d5d6b")
#let line-color = rgb("#e2e2e8")
#let soft = rgb("#f4f4f7")

#set document(title: d.customer + " – " + d.series + " – " + d.date_iso + " minutes")
#set page(
  paper: "us-letter",
  margin: (x: 0.85in, top: 0.8in, bottom: 0.9in),
  footer: context {
    set text(8pt, fill: muted)
    [#d.customer · #d.series · #d.date_iso]
    h(1fr)
    [Page #counter(page).display() of #counter(page).final().first()]
  },
)
#set text(
  font: ("Helvetica Neue", "Helvetica", "Arial", "Segoe UI", "Liberation Sans", "DejaVu Sans", "Libertinus Serif"),
  size: 10.5pt,
  fill: ink,
)
#set par(leading: 0.62em, spacing: 0.9em)

// Multi-line text from the app: keep its line breaks.
#let lines(s) = s.split("\n").map(l => [#l]).join(linebreak())

#let section(title, body) = {
  block(above: 1.5em, below: 0.7em, sticky: true)[
    #set text(9pt, weight: "bold", fill: accent, tracking: 0.06em)
    #upper(title)
    #v(-0.55em)
    #line(length: 100%, stroke: 0.6pt + line-color)
  ]
  body
}

#let none-text = text(fill: muted)[None recorded.]

#let meta(..parts) = text(9pt, fill: muted, parts.pos().filter(p => p != none and p != "").join(" · "))

// 1. Header
#place(top + right, dy: -0.12in, image("/logo.png", height: 0.4in))
#text(9pt, fill: muted, tracking: 0.04em)[#upper(d.customer) · #d.series]
#v(0.2em)
#text(20pt, weight: "bold")[#d.title]
#v(0.1em)
#text(11pt)[#d.date]
#if d.start != none [
  #linebreak()
  #text(10pt, fill: muted)[
    #d.start#if d.end != none [ – #d.end]#if d.duration != none [ (#d.duration)]
  ]
]
#if d.owner != none [
  #linebreak()
  #text(10pt, fill: muted)[Owner: #d.owner]
]

// 2. Attendees
#section("Attendees", {
  if d.attendees.len() == 0 { none-text }
  for g in d.attendees {
    block(above: 0.3em, below: 0.9em)[
      #text(9pt, weight: "bold", fill: muted)[#upper(g.label)]
      #linebreak()
      #g.people.map(p => [#p.name#if p.title != "" [, #text(fill: muted)[#p.title]]#if p.joined != none [ #text(fill: muted)[(#p.joined)]]]).join([; ])
    ]
  }
  if d.absent.len() > 0 {
    block(above: 0.3em, below: 0.2em)[
      #text(9pt, weight: "bold", fill: muted)[ABSENT]
      #linebreak()
      #d.absent.map(p => [#p.name #text(fill: muted)[(#p.side)]]).join([; ])
    ]
  }
})

// 3. Summary
#if d.summary != none {
  section(if d.summary.ai { "Summary (AI-generated)" } else { "Summary" }, {
    block(fill: soft, inset: 10pt, radius: 4pt, width: 100%)[
      #for b in d.summary.blocks {
        if b.kind == "heading" {
          block(above: 0.8em, below: 0.35em, sticky: true, text(weight: "bold", b.text))
        } else if b.kind == "bullet" {
          block(above: 0.35em, below: 0.35em, grid(columns: (1em, 1fr), [•], b.text))
        } else {
          block(above: 0.5em, below: 0.5em, b.text)
        }
      }
      #if d.summary.ai [
        #v(0.3em)
        #text(8pt, fill: muted)[Generated#if d.summary.provider != none [ by #d.summary.provider] and reviewed before sending.]
      ]
    ]
  })
}

// 4. Decisions
#section("Decisions", {
  if d.decisions.len() == 0 { none-text }
  for (i, x) in d.decisions.enumerate() {
    block(below: 0.9em, breakable: false)[
      #text(weight: "bold")[#(i + 1). #x.title]
      #if x.body != "" [ #linebreak() #lines(x.body) ]
      #if x.decided_by.len() > 0 or x.tasks.len() > 0 [
        #linebreak()
        #meta(
          if x.decided_by.len() > 0 { "Decided by " + x.decided_by.join(", ") },
          if x.tasks.len() > 0 { "Tasks: " + x.tasks.join(", ") },
        )
      ]
    ]
  }
})

// 5. New tasks
#section("New tasks", {
  if d.new_tasks.len() == 0 { none-text }
  for t in d.new_tasks {
    block(below: 0.9em, breakable: false)[
      #text(font: "DejaVu Sans Mono", size: 9pt, fill: muted)[#t.key]
      #h(0.4em)
      #text(weight: "bold")[#t.title]
      #linebreak()
      #meta(
        if t.primary != none { "Owner: " + t.primary } else if t.teams.len() == 0 { "Unassigned" },
        if t.secondary.len() > 0 { "Also: " + t.secondary.join(", ") },
        if t.teams.len() > 0 { (if t.teams.len() == 1 { "Team: " } else { "Teams: " }) + t.teams.join(", ") },
        "Severity " + t.severity,
        "Criticality " + t.criticality,
        if t.due != none { "Due " + t.due },
        t.status,
      )
    ]
  }
})

// 6. Updated tasks
#section("Updated tasks", {
  if d.updated_tasks.len() == 0 { none-text }
  for t in d.updated_tasks {
    block(below: 0.9em, breakable: false)[
      #text(font: "DejaVu Sans Mono", size: 9pt, fill: muted)[#t.key]
      #h(0.4em)
      #text(weight: "bold")[#t.title]
      #h(1fr)
      #text(9pt, fill: muted)[#t.status · #str(t.percent)%]
      #for u in t.updates [
        #block(above: 0.4em, inset: (left: 10pt), stroke: (left: 1.5pt + line-color))[
          #text(9pt, fill: muted)[#u.time#if u.percent != none [ · #str(u.percent)%]]
          #if u.body != "" [ #linebreak() #lines(u.body) ]
        ]
      ]
    ]
  }
})

// 7. Notes
#section("Notes", {
  if d.notes.len() == 0 { none-text }
  for n in d.notes {
    block(below: 0.8em, inset: (left: 10pt), stroke: (left: 1.5pt + line-color))[#lines(n)]
  }
})

// 8. Open items snapshot (matches the dashboard gauges)
#section("Open items snapshot", {
  let s = d.snapshot
  let cell(label, n) = box(width: 100%, inset: (y: 6pt), stroke: 0.6pt + line-color, radius: 4pt)[
    #align(center)[#text(16pt, weight: "bold")[#str(n)] #linebreak() #text(8pt, fill: muted)[#label]]
  ]
  grid(
    columns: (1fr,) * 5,
    gutter: 6pt,
    cell("Open", s.open),
    cell("In progress", s.in_progress),
    cell("Pending", s.pending),
    cell("Delayed", s.delayed),
    cell("Closed", s.closed),
  )
})

#v(1fr)
#text(8pt, fill: muted)[Generated by Cadenze on #d.generated_at.]
