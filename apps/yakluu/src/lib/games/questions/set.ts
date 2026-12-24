/** One mode's questions. Each list is long, and nothing in it repeats. */
export interface QuestionSet {
  /** "Truth": asked of the player whose turn it is. */
  truth: string[];
  /** "Dare": something to do now, over chat or a call. */
  dare: string[];
  /** "Would you rather": two choices, without the "Would you rather" and the "or". */
  rather: [string, string][];
  /** "Never have I ever": what comes after "Never have I ever ". */
  never: string[];
  /** "Who's most likely to": what comes after "Who's most likely to ", with a "?". */
  likely: string[];
  /** "This or that": two short things to pick from. */
  pick: [string, string][];
  /** "How well do you know me?": asked about the player whose turn it is, as "me" and "my". */
  know: string[];
}
