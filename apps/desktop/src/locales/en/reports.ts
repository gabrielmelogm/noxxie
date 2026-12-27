import type { Translation } from "@/i18n";
import type pt from "../pt-BR/reports";

export default {
  report: "Report",
  reportMessage: "Report message",
  reportUser: "Report person",
  messageTitle: "Report {name}'s message",
  userTitle: "Report {name}",
  lede: "The Noxxie team will review it. The person won't know you reported them.",
  reason: "Reason",
  chooseReason: "Choose a reason",
  spam: "Spam or scam",
  harassment: "Harassment or bullying",
  hate: "Hate speech",
  sexual: "Unwanted sexual content",
  minors: "Abuse or exploitation of minors",
  violence: "Violence or threats",
  impersonation: "Impersonation",
  other: "Something else",
  details: "Details (optional)",
  detailsPlaceholder: "Tell us what happened",
  sendReport: "Send report",
  sending: "Sending…",
  sent: "Report sent. Thanks for letting us know.",
  deletedUser: "Deleted user",
  noContent: "No text",
} satisfies Translation<typeof pt>;
