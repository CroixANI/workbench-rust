#!/usr/bin/env python3
"""A stand-in for `az` with made-up work items, for looking at the interface without Azure DevOps.

Set WORKBENCH_AZ_BIN to this file. It answers `az boards query` (every item whose title contains
the text between quotes after `contains`, or whose id is asked for) and `az boards work-item show`.
"""
import json, re, sys, time

def item(number, kind, state, title, description=""):
    fields = {"System.Id": number, "System.WorkItemType": kind, "System.State": state, "System.Title": title,
              "System.AssignedTo": {"displayName": "Alex Example"}, "System.Description": description}
    return {"id": number, "rev": 3, "multilineFieldsFormat": {}, "fields": fields}

ITEMS = [
    item(4120, "Product Backlog Item", "Committed", "Export orders to CSV",
         "<div>A manager can download the <b>filtered</b> order list as a CSV file that opens correctly in Excel.</div>"
         "<h3>Not in scope</h3><ul><li>XLSX</li><li>Scheduled reports</li></ul>"),
    item(4101, "Feature", "In Progress", "Order export"),
    item(4133, "Task", "In Progress", "Add export endpoint"),
    item(4177, "Bug", "New", "Export drops rows with commas", "<p>A customer name with a comma breaks the row.</p>"),
    item(4125, "Product Backlog Item", "New", "Export order history as XLSX"),
    item(4190, "Bug", "Approved", "Export button stays disabled"),
]

args = sys.argv[1:]
time.sleep(0.4)
if args[:2] == ["boards", "query"]:
    wiql = args[args.index("--wiql") + 1]
    text = re.search(r"contains '([^']*)'", wiql).group(1).lower()
    by_id = re.search(r"\[System\.Id\] = (\d+)", wiql)
    found = [i for i in ITEMS if text in i["fields"]["System.Title"].lower() or (by_id and i["id"] == int(by_id.group(1)))]
    if found:
        print(json.dumps(found))
elif args[:3] == ["boards", "work-item", "show"]:
    wanted = int(args[args.index("--id") + 1])
    found = [i for i in ITEMS if i["id"] == wanted]
    if not found:
        sys.stderr.write(f"ERROR: TF401232: Work item {wanted} does not exist.\n")
        sys.exit(1)
    print(json.dumps(found[0]))
else:
    sys.stderr.write("ERROR: unexpected arguments\n")
    sys.exit(1)
