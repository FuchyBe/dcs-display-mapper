# Builds the Discord webhook message for a GitHub release.
# Input: the release JSON (GitHub API). Args: $role = Discord role id to mention ("" = none).
. as $rel
| ($rel.name // $rel.tag_name) as $title
# release notes without the download / SmartScreen / support boilerplate and the hashes
# (those stay on GitHub; the embed has its own download link)
| ($rel.body // ""
   | gsub("\r"; "")
   | split("### SHA-256")[0]
   | split("\n\n")
   | map(select(test("^\\s*(\\*\\*Download|Windows may show|Help, bugs)") | not))
   | join("\n\n")
   | sub("\\s+$"; "")
   | gsub("(?m)^#{1,6} (?<h>.+)$"; "**\(.h)**")
   | if length > 3500 then .[0:3500] + "…" else . end) as $notes
| ([$rel.assets[]? | select(.name == "DCS-Display-Mapper.exe") | .browser_download_url][0] // $rel.html_url) as $exe
| {
    username: "DCS Display Mapper",
    content: ((if $role != "" then "<@&\($role)> " else "" end)
              + "🚀 **\($title)** — nouvelle version disponible · new version available"),
    allowed_mentions: { parse: [], roles: (if $role != "" then [$role] else [] end) },
    embeds: [{
      title: $title,
      url: $rel.html_url,
      description: $notes,
      color: 2667622,
      fields: [{
        name: "Téléchargement · Download",
        value: "[DCS-Display-Mapper.exe](\($exe)) · [Notes, manuels, SHA-256](\($rel.html_url))"
      }],
      footer: { text: "Aucun accès réseau, aucune télémétrie · No network access, no telemetry" }
    }]
  }
