/-
Models of nine algorithms used by Plume, with proofs. Needs only Lean 4 itself:

    lean proofs/Plume.lean

What is proved is a property of the *models* below. That the Rust code behaves like
the models is checked by random tests (crates/plume/tests/model.rs), not proved. The
tests look at results: amounts of work and the sharing out of bands (9) are not tested.
-/

/-! ## 1. Line breaking

A piece of text is a list of items `(gap, width)`: `gap` is the space in front of the
item, which counts only if the item is not first on its line. `W` is the line width. -/
namespace Lines

/-- `Way W ws u n`: the items `ws` can be set on `n` lines with `u` used on the last one.
Every choice of break points is a `Way`; an item too wide for any line gets its own. -/
inductive Way (W : Nat) : List (Nat × Nat) → Nat → Nat → Prop
  | first (g w) : Way W [(g, w)] w 1
  | join {ws u n} (g w) : Way W ws u n → u + g + w ≤ W → Way W (ws ++ [(g, w)]) (u + g + w) n
  | brk {ws u n} (g w) : Way W ws u n → Way W (ws ++ [(g, w)]) w (n + 1)

/-- The engine's step. The state is only `(used, lines)`: two numbers. -/
def step (W : Nat) (s : Nat × Nat) (i : Nat × Nat) : Nat × Nat :=
  if s.2 = 0 then (i.2, 1)
  else if s.1 + i.1 + i.2 ≤ W then (s.1 + i.1 + i.2, s.2)
  else (i.2, s.2 + 1)

/-- One pass from left to right: each item is looked at once. -/
def greedy (W : Nat) (ws : List (Nat × Nat)) : Nat × Nat := ws.foldl (step W) (0, 0)

theorem greedy_snoc (W ws i) : greedy W (ws ++ [i]) = step W (greedy W ws) i := by
  simp [greedy, List.foldl_append]

/-- No way of breaking is ahead of the greedy one, at any point of the text. -/
theorem ahead {W ws u n} (h : Way W ws u n) :
    0 < (greedy W ws).2 ∧ ((greedy W ws).2 < n ∨ ((greedy W ws).2 = n ∧ (greedy W ws).1 ≤ u)) := by
  induction h with
  | first g w => simp [greedy, step]
  | join g w _ fit ih =>
    rw [greedy_snoc]; unfold step
    split
    · omega
    · split <;> simp only [] <;> omega
  | brk g w _ ih =>
    rw [greedy_snoc]; unfold step
    split
    · omega
    · split <;> simp only [] <;> omega

/-- **Fewest lines**: every valid way of breaking uses at least as many lines. -/
theorem fewest {W ws u n} (h : Way W ws u n) : (greedy W ws).2 ≤ n := by
  have := ahead h; omega

/-- And the greedy result is itself a valid way. -/
theorem valid (W ws) (i : Nat × Nat) : Way W (ws ++ [i]) (greedy W (ws ++ [i])).1 (greedy W (ws ++ [i])).2 := by
  have key : ∀ (rs : List (Nat × Nat)) (i), Way W (rs.reverse ++ [i])
      (greedy W (rs.reverse ++ [i])).1 (greedy W (rs.reverse ++ [i])).2 := by
    intro rs
    induction rs with
    | nil => intro i; simpa [greedy, step] using Way.first (W := W) i.1 i.2
    | cons a rs ih =>
      intro i
      have h := ih a
      have p := (ahead h).1
      simp only [List.reverse_cons]
      rw [greedy_snoc W (rs.reverse ++ [a]) i]
      unfold step
      split
      · omega
      · split
        · rename_i fit; exact Way.join i.1 i.2 h fit
        · exact Way.brk i.1 i.2 h
  simpa using key ws.reverse i

/-- **Lower bound on time**: whatever the text around it, the width of any one item can
change the number of lines. So a correct algorithm has to look at every item, and the
greedy pass, which looks at each exactly once, reads as little as possible. -/
theorem must_read (W : Nat) (before after : List (Nat × Nat))
    (zb : ∀ i ∈ before, i = (0, 0)) (za : ∀ i ∈ after, i = (0, 0)) (ne : before ≠ [] ∨ after ≠ []) :
    (greedy W (before ++ [(0, 0)] ++ after)).2 ≠ (greedy W (before ++ [(0, W + 1)] ++ after)).2 := by
  have flat : ∀ (l : List (Nat × Nat)) (u n : Nat), (∀ i ∈ l, i = (0, 0)) → 0 < n → u ≤ W →
      l.foldl (step W) (u, n) = (u, n) := by
    intro l; induction l with
    | nil => intros; rfl
    | cons a l ih =>
      intro u n z hn hu
      have ha : a = (0, 0) := z a (by simp)
      have : step W (u, n) a = (u, n) := by
        subst ha; unfold step; simp only []
        split
        · omega
        · simp [hu]
      rw [List.foldl_cons, this]
      exact ih u n (fun i hi => z i (by simp [hi])) hn hu
  have zero : ∀ (l : List (Nat × Nat)), (∀ i ∈ l, i = (0, 0)) → l ≠ [] → l.foldl (step W) (0, 0) = (0, 1) := by
    intro l z h
    cases l with
    | nil => exact absurd rfl h
    | cons a l =>
      have ha : a = (0, 0) := z a (by simp)
      subst ha
      exact flat l 0 1 (fun i hi => z i (by simp [hi])) (by omega) (by omega)
  have wide : ∀ (l : List (Nat × Nat)) (n : Nat), (∀ i ∈ l, i = (0, 0)) → 0 < n →
      n ≤ (l.foldl (step W) (W + 1, n)).2 ∧ (l ≠ [] → n < (l.foldl (step W) (W + 1, n)).2) := by
    intro l n z hn
    cases l with
    | nil => simp
    | cons a l =>
      have ha : a = (0, 0) := z a (by simp)
      subst ha
      have : step W (W + 1, n) (0, 0) = (0, n + 1) := by
        unfold step; simp only []
        split
        · omega
        · split
          · omega
          · rfl
      rw [List.foldl_cons, this, flat l 0 (n + 1) (fun i hi => z i (by simp [hi])) (by omega) (by omega)]
      constructor
      · simp only []; omega
      · intro _; simp only []; omega
  have left : (greedy W (before ++ [(0, 0)] ++ after)).2 = 1 := by
    unfold greedy
    rw [zero _ _ (by simp)]
    intro i hi
    simp only [List.mem_append, List.mem_singleton] at hi
    rcases hi with (h | h) | h
    · exact zb i h
    · exact h
    · exact za i h
  rw [left]
  unfold greedy
  rw [List.foldl_append, List.foldl_append]
  by_cases hb : before = []
  · subst hb
    have ha : after ≠ [] := by simpa using ne
    have := (wide after 1 za (by omega)).2 ha
    simp only [List.foldl_nil, List.foldl_cons, step] at *
    simp only [ite_true] at *
    omega
  · rw [zero before zb hb]
    have s : [(0, W + 1)].foldl (step W) (0, 1) = (W + 1, 2) := by
      simp [step]
    rw [s]
    have := (wide after 2 za (by omega)).1
    omega

/-- **Lower bound on memory**: take any one-pass algorithm at all, with any type `σ` of
states, that gets the number of lines right. After reading one item of width `a` or one
of width `b` (both at most `W`) it must be in different states. So it needs at least one
state for each used width `0 … W`: the `used` number kept by `step` can't be avoided. -/
theorem must_remember {σ : Type} (W : Nat) (init : σ) (next : σ → Nat × Nat → σ) (out : σ → Nat)
    (right : ∀ ws, out (ws.foldl next init) = (greedy W ws).2)
    {a b : Nat} (ha : a ≤ W) (hb : b ≤ W) (same : next init (0, a) = next init (0, b)) : a = b := by
  have go : ∀ {a b : Nat}, a ≤ W → b ≤ W → next init (0, a) = next init (0, b) → ¬ a < b := by
    intro a b ha hb same lt
    have h1 := right [(0, a), (0, W - a)]
    have h2 := right [(0, b), (0, W - a)]
    simp only [List.foldl_cons, List.foldl_nil] at h1 h2
    rw [same, h2] at h1
    have e1 : (greedy W [(0, a), (0, W - a)]).2 = 1 := by
      have : a + (W - a) ≤ W := by omega
      simp [greedy, step, this]
    have e2 : (greedy W [(0, b), (0, W - a)]).2 = 2 := by
      have : ¬ (b + (W - a) ≤ W) := by omega
      simp [greedy, step, this]
    omega
  have h1 := go ha hb same
  have h2 := go hb ha same.symm
  omega

end Lines

/-! ## 2. Margin collapsing

CSS 2.1 §8.3.1: the collapsed margin is the largest positive margin minus the largest
magnitude of the negative ones. The engine keeps those two numbers and never the list. -/
namespace Margins

structure Strut where
  pos : Nat
  neg : Nat

def Strut.join (a b : Strut) : Strut := ⟨max a.pos b.pos, max a.neg b.neg⟩
def Strut.zero : Strut := ⟨0, 0⟩
def Strut.of (m : Int) : Strut := ⟨m.toNat, (-m).toNat⟩
def Strut.value (s : Strut) : Int := (s.pos : Int) - (s.neg : Int)

theorem join_assoc (a b c : Strut) : (a.join b).join c = a.join (b.join c) := by
  simp [Strut.join, Nat.max_assoc]
theorem join_comm (a b : Strut) : a.join b = b.join a := by
  simp [Strut.join, Nat.max_comm]
theorem join_self (a : Strut) : a.join a = a := by simp [Strut.join]
theorem zero_join (a : Strut) : Strut.zero.join a = a := by simp [Strut.join, Strut.zero]
theorem join_zero (a : Strut) : a.join Strut.zero = a := by rw [join_comm, zero_join]

/-- What the specification asks for, computed from the whole list of adjoining margins. -/
def spec (ms : List Int) : Int :=
  ((ms.map Int.toNat).foldr max 0 : Nat) - ((ms.map fun m => (-m).toNat).foldr max 0 : Nat)

def collapse (ms : List Int) : Strut := ms.foldr (fun m s => (Strut.of m).join s) Strut.zero

theorem collapse_spec (ms : List Int) : (collapse ms).value = spec ms := by
  have : ∀ ms : List Int, collapse ms =
      ⟨(ms.map Int.toNat).foldr max 0, (ms.map fun m => (-m).toNat).foldr max 0⟩ := by
    intro ms
    induction ms with
    | nil => rfl
    | cons m ms ih =>
      have : collapse (m :: ms) = (Strut.of m).join (collapse ms) := rfl
      rw [this, ih]; simp [Strut.join, Strut.of]
  rw [this]; rfl

/-- Boxes nest: margins of a box adjoin those of its first and last children. -/
inductive Box where
  | node (top : Int) (inner : List Box) (bottom : Int)

mutual
def Box.margins : Box → List Int
  | .node t inner b => t :: (allMargins inner ++ [b])
def allMargins : List Box → List Int
  | [] => []
  | b :: bs => b.margins ++ allMargins bs
end
mutual
def Box.strut : Box → Strut
  | .node t inner b => (Strut.of t).join ((allStruts inner).join (Strut.of b))
def allStruts : List Box → Strut
  | [] => Strut.zero
  | b :: bs => b.strut.join (allStruts bs)
end

theorem collapse_append (a b : List Int) : collapse (a ++ b) = (collapse a).join (collapse b) := by
  induction a with
  | nil => simp [collapse, zero_join]
  | cons m a ih =>
    have h : ∀ l, collapse (m :: l) = (Strut.of m).join (collapse l) := fun _ => rfl
    rw [List.cons_append, h, h, ih, join_assoc]

-- **One pass is enough**: joining struts up the tree gives the same as collecting all
-- adjoining margins of an empty nest of boxes first.
mutual
theorem strut_eq : ∀ b : Box, b.strut = collapse b.margins
  | .node t inner b => by
    have h : ∀ l, collapse (t :: l) = (Strut.of t).join (collapse l) := fun _ => rfl
    have one : collapse [b] = Strut.of b := join_zero _
    rw [Box.strut, Box.margins, h, collapse_append, allStruts_eq inner, one]
theorem allStruts_eq : ∀ bs : List Box, allStruts bs = collapse (allMargins bs)
  | [] => rfl
  | b :: bs => by rw [allStruts, allMargins, collapse_append, strut_eq b, allStruts_eq bs]
end

end Margins

/-! ## 3. Painting in bands

The picture is cut into bands of `b` rows (the last may be shorter), painted by several
threads at once. Band `k` owns the rows from `k * b` up to `min ((k + 1) * b) h`. -/
namespace Bands

def owns (h b k y : Nat) : Prop := k * b ≤ y ∧ y < min ((k + 1) * b) h
def count (h b : Nat) : Nat := (h + b - 1) / b

/-- **Every row is painted, and by one band only**: threads never write the same pixel. -/
theorem one_owner (h b y : Nat) (hb : 0 < b) (hy : y < h) :
    y / b < count h b ∧ owns h b (y / b) y ∧ ∀ k, owns h b k y → k = y / b := by
  have d := Nat.div_add_mod y b
  have m := Nat.mod_lt y hb
  have c : y / b * b = b * (y / b) := Nat.mul_comm _ _
  refine ⟨?_, ⟨by omega, ?_⟩, ?_⟩
  · unfold count
    apply (Nat.lt_div_iff_mul_lt hb).mpr
    omega
  · rw [Nat.add_mul, Nat.one_mul]; omega
  · intro k ⟨lo, hi⟩
    have hi' : y < (k + 1) * b := by omega
    have h1 : k ≤ y / b := (Nat.le_div_iff_mul_le hb).mpr lo
    have h2 : y / b < k + 1 := (Nat.div_lt_iff_lt_mul hb).mpr hi'
    omega

end Bands

/-! ## 4. Sharing styles

`Styler::compute` looks a style up by what it is made from, the rules and the part of the
parent they can see, and makes it only if it is not there. `f` makes a style from a key. -/
namespace Sharing
variable {K V : Type} [DecidableEq K]

/-- The styles for the elements with keys `ks`, and the table of `(key, style)` at the end.
Each entry of the table was computed, and is stored, once. -/
def run (f : K → V) : List K → List (K × V) → List V × List (K × V)
  | [], t => ([], t)
  | k :: ks, t =>
    match t.find? (fun e => e.1 = k) with
    | some e => let r := run f ks t; (e.2 :: r.1, r.2)
    | none => let r := run f ks ((k, f k) :: t); (f k :: r.1, r.2)

theorem run_spec (f : K → V) (ks : List K) : ∀ t : List (K × V), (∀ e ∈ t, e.2 = f e.1) → (t.map (·.1)).Nodup →
    (run f ks t).1 = ks.map f ∧ ((run f ks t).2.map (·.1)).Nodup ∧ (∀ e ∈ (run f ks t).2, e.2 = f e.1) ∧
    ∀ k, k ∈ (run f ks t).2.map (·.1) ↔ k ∈ ks ∨ k ∈ t.map (·.1) := by
  induction ks with
  | nil => intro t h n; exact ⟨rfl, n, h, by simp [run]⟩
  | cons k ks ih =>
    intro t h n
    unfold run
    split
    · rename_i e he
      have hk : e.1 = k := by simpa using List.find?_some he
      have hm := List.mem_of_find?_eq_some he
      obtain ⟨a, b, c, d⟩ := ih t h n
      refine ⟨by simp [a, h e hm, hk], b, c, fun x => ?_⟩
      have : k ∈ t.map (·.1) := List.mem_map.mpr ⟨e, hm, hk⟩
      simp only [d x, List.mem_cons]
      constructor
      · rintro (h | h) <;> simp [h]
      · rintro ((h | h) | h)
        · subst h; exact .inr this
        · exact .inl h
        · exact .inr h
    · rename_i he
      have new : k ∉ t.map (·.1) := by
        intro hk
        obtain ⟨e, hm, hk⟩ := List.mem_map.mp hk
        have := List.find?_eq_none.mp he e hm
        simp [hk] at this
      obtain ⟨a, b, c, d⟩ := ih ((k, f k) :: t) (by simpa using h) (by simpa using ⟨by simpa using new, n⟩)
      refine ⟨by simp [a], b, c, fun x => ?_⟩
      simp only [d x, List.map_cons, List.mem_cons]
      constructor
      · rintro (h | h | h) <;> simp [h]
      · rintro ((h | h) | h) <;> simp [h]

/-- **Sharing changes nothing**: every element gets the style made for it alone. -/
theorem same (f : K → V) (ks : List K) : (run f ks []).1 = ks.map f :=
  (run_spec f ks [] (by simp) (by simp)).1

theorem length_le_of_subset : ∀ {a b : List K}, a.Nodup → (∀ x ∈ a, x ∈ b) → a.length ≤ b.length
  | [], _, _, _ => by simp
  | x :: a, b, n, s => by
    have n := List.nodup_cons.mp n
    have hx : x ∈ b := s x (by simp)
    have := length_le_of_subset (a := a) (b := b.erase x) n.2 fun y hy =>
      (List.mem_erase_of_ne (by rintro rfl; exact n.1 hy)).mpr (s y (by simp [hy]))
    have := List.length_erase_of_mem hx
    have := List.length_pos_of_mem hx
    simp only [List.length_cons]; omega

/-- **As few as can be**: the table holds one style per different key. Any other collection
of keys `other` that covers the elements is at least as long; so is the list of elements. -/
theorem fewest (f : K → V) (ks other : List K) (cover : ∀ k ∈ ks, k ∈ other) :
    (run f ks []).2.length ≤ other.length := by
  obtain ⟨_, n, _, m⟩ := run_spec f ks [] (by simp) (by simp)
  have := length_le_of_subset n (b := other) (fun x hx => cover x (by simpa using (m x).mp hx))
  simpa using this

theorem at_most_elements (f : K → V) (ks : List K) : (run f ks []).2.length ≤ ks.length :=
  fewest f ks ks (fun _ h => h)

end Sharing

/-! ## 5. Caches with a limit

The caches of glyphs (`Inner::glyph`, in bytes) and of shaped words (`shape_word`, in words)
are emptied when they are found over their limit, just before something is added. -/
namespace Caches

/-- `(held, flushes)` after adding a thing of size `s`. -/
def step (cap : Nat) (c : Nat × Nat) (s : Nat) : Nat × Nat :=
  if cap < c.1 then (s, c.2 + 1) else (c.1 + s, c.2)
def run (cap : Nat) (l : List Nat) : Nat × Nat := l.foldl (step cap) (0, 0)

theorem run_snoc (cap l s) : run cap (l ++ [s]) = step cap (run cap l) s := by
  simp [run, List.foldl_append]

theorem snoc_cases {α} (l : List α) : l = [] ∨ ∃ a x, l = a ++ [x] := by
  rcases List.eq_nil_or_concat l with h | ⟨a, x, h⟩
  · exact .inl h
  · exact .inr ⟨a, x, by simpa using h⟩

/-- **Memory has a ceiling**: whatever is asked for and however long the program runs, a
cache never holds more than its limit and one more thing. (`l` is any history, so this is
true at every moment.) -/
theorem ceiling (cap g : Nat) (l : List Nat) (small : ∀ s ∈ l, s ≤ g) : (run cap l).1 ≤ cap + g := by
  rcases snoc_cases l with h | ⟨a, x, h⟩
  · subst h; simp [run]
  · subst h
    have := small x (by simp)
    rw [run_snoc]; unfold step; split <;> simp only [] <;> omega

theorem account (cap : Nat) (l : List Nat) : ∀ c : Nat × Nat,
    (l.foldl (step cap) c).2 * (cap + 1) + (l.foldl (step cap) c).1 ≤ c.2 * (cap + 1) + c.1 + l.sum := by
  induction l with
  | nil => intro c; simp
  | cons s l ih =>
    intro c
    have := ih (step cap c s)
    simp only [List.foldl_cons, List.sum_cons]
    have h : (step cap c s).2 * (cap + 1) + (step cap c s).1 ≤ c.2 * (cap + 1) + c.1 + s := by
      unfold step; split
      · simp only [Nat.add_mul, Nat.one_mul]; omega
      · simp only []; omega
    omega

/-- **Emptying is rare**: between two flushes more than a full cache of new things has to
arrive. So `n` flushes need more than `n * cap` of additions. -/
theorem rare (cap : Nat) (l : List Nat) : (run cap l).2 * (cap + 1) ≤ l.sum := by
  have := account cap l (0, 0)
  simp only [run]; simp only [Nat.zero_mul, Nat.zero_add] at this; omega

end Caches

/-! ## 6. Pictures within a budget

Decoded pictures are kept until they take more than a budget. Then `Images::trim` removes
the one not drawn for the longest time, again and again. Pictures drawn in the current frame
(`now`) are never removed. -/
namespace Budget

structure Pic where
  size : Nat
  used : Nat
deriving DecidableEq

def total (l : List Pic) : Nat := (l.map Pic.size).sum

/-- The first picture among those with the oldest use before `now`. -/
def oldest (now : Nat) : List Pic → Option Pic
  | [] => none
  | p :: l =>
    match oldest now l with
    | none => if p.used < now then some p else none
    | some q => if p.used < now ∧ p.used ≤ q.used then some p else some q

theorem oldest_none {now} : ∀ {l}, oldest now l = none → ∀ p ∈ l, now ≤ p.used
  | [], _, p, h => by simp at h
  | p :: l, h, q, hq => by
    unfold oldest at h
    split at h
    · rename_i e
      split at h
      · simp at h
      · rcases List.mem_cons.mp hq with rfl | hq
        · omega
        · exact oldest_none e q hq
    · split at h <;> simp at h
theorem oldest_some {now} : ∀ {l p}, oldest now l = some p → p ∈ l ∧ p.used < now ∧ ∀ q ∈ l, p.used ≤ q.used
  | [], p, h => by simp [oldest] at h
  | a :: l, p, h => by
    unfold oldest at h
    split at h
    · rename_i e
      split at h
      · cases h
        refine ⟨by simp, by assumption, fun q hq => ?_⟩
        rcases List.mem_cons.mp hq with rfl | hq
        · omega
        · have := oldest_none e q hq; omega
      · simp at h
    · rename_i b e
      obtain ⟨m, lt, le⟩ := oldest_some e
      split at h
      · cases h
        refine ⟨by simp, by omega, fun q hq => ?_⟩
        rcases List.mem_cons.mp hq with rfl | hq
        · omega
        · have := le q hq; omega
      · cases h
        refine ⟨by simp [m], lt, fun q hq => ?_⟩
        rcases List.mem_cons.mp hq with rfl | hq
        · omega
        · exact le q hq

def trim (budget now : Nat) (l : List Pic) : List Pic :=
  if total l ≤ budget then l
  else match _h : oldest now l with
    | none => l
    | some p => trim budget now (l.erase p)
termination_by l.length
decreasing_by
  have m := (oldest_some _h).1
  have := List.length_erase_of_mem m
  have := List.length_pos_of_mem m
  omega

theorem total_erase {l : List Pic} {p} (h : p ∈ l) : total (l.erase p) + p.size = total l := by
  induction l with
  | nil => simp at h
  | cons a l ih =>
    by_cases e : a = p
    · subst e; simp [total]; omega
    · have := ih (by simpa [Ne.symm e] using h)
      rw [List.erase_cons_tail (by simpa using e)]
      simp only [total, List.map_cons, List.sum_cons] at *; omega

/-- What the frame being drawn needs. -/
def needed (now : Nat) (l : List Pic) : List Pic := l.filter (fun p => now ≤ p.used)

theorem needed_erase {now p} (hp : p.used < now) : ∀ l : List Pic, needed now (l.erase p) = needed now l
  | [] => rfl
  | a :: l => by
    by_cases e : a = p
    · subst e; simp [needed, show ¬ now ≤ a.used by omega]
    · rw [List.erase_cons_tail (by simpa using e)]
      have := needed_erase hp l
      simp only [needed, List.filter_cons] at *
      split <;> simp [this]

/-- **Nothing on the screen is lost.** -/
theorem keeps (budget now : Nat) (l : List Pic) : needed now (trim budget now l) = needed now l := by
  induction l using trim.induct budget now with
  | case1 l h => rw [trim, ite_eq_left h]
  | case2 l h _ => rw [trim, ite_eq_right h]; split <;> simp_all
  | case3 l h p e ih =>
    rw [trim, ite_eq_right h]
    split
    · simp_all
    · rename_i q e'
      rw [e] at e'; cases e'
      rw [ih, needed_erase (oldest_some e).2.1]

theorem fits (budget now : Nat) (l : List Pic) :
    total (trim budget now l) ≤ budget ∨ ∀ p ∈ trim budget now l, now ≤ p.used := by
  induction l using trim.induct budget now with
  | case1 l h => rw [trim, ite_eq_left h]; exact .inl h
  | case2 l h e =>
    rw [trim, ite_eq_right h]
    split
    · exact .inr (oldest_none e)
    · simp_all
  | case3 l h p e ih =>
    rw [trim, ite_eq_right h]
    split
    · simp_all
    · rename_i q e'
      rw [e] at e'; cases e'; exact ih

/-- **Memory has a ceiling**: after trimming, the pictures take no more than the budget, or
exactly what the current frame needs if that alone is more. -/
theorem ceiling (budget now : Nat) (l : List Pic) :
    total (trim budget now l) ≤ max budget (total (needed now l)) := by
  rcases fits budget now l with h | h
  · omega
  · have k := keeps budget now l
    have : needed now (trim budget now l) = trim budget now l :=
      List.filter_eq_self.mpr (by simpa using h)
    rw [← k, this]; omega

theorem sub (budget now : Nat) (l : List Pic) : ∀ q ∈ trim budget now l, q ∈ l := by
  induction l using trim.induct budget now with
  | case1 l h => rw [trim, ite_eq_left h]; exact fun _ h => h
  | case2 l h e => rw [trim, ite_eq_right h]; split <;> simp_all
  | case3 l h p e ih =>
    rw [trim, ite_eq_right h]
    split
    · simp_all
    · rename_i q e'
      rw [e] at e'; cases e'
      exact fun q hq => List.mem_of_mem_erase (ih q hq)

/-- **Oldest first**: what was removed had not been drawn more recently than anything kept. -/
theorem oldest_first (budget now : Nat) (l : List Pic) :
    ∀ p ∈ l, p ∉ trim budget now l → ∀ q ∈ trim budget now l, p.used ≤ q.used := by
  induction l using trim.induct budget now with
  | case1 l h => rw [trim, ite_eq_left h]; exact fun p hp no => absurd hp no
  | case2 l h e =>
    rw [trim, ite_eq_right h]
    split
    · exact fun p hp no => absurd hp no
    · simp_all
  | case3 l h p e ih =>
    have s := sub budget now (l.erase p)
    rw [trim, ite_eq_right h]
    split
    · simp_all
    · rename_i r e'
      rw [e] at e'; cases e'
      intro a ha no q hq
      by_cases same : a = p
      · subst same
        exact (oldest_some e).2.2 q (List.mem_of_mem_erase (s q hq))
      · exact ih a ((List.mem_erase_of_ne same).mpr ha) no q hq

/-- **No more than needed**: if anything was removed, then with the last thing removed
still there it would have been over the budget. -/
theorem lazy (budget now : Nat) (l : List Pic) :
    trim budget now l = l ∨ ∃ p ∈ l, budget < total (trim budget now l) + p.size := by
  induction l using trim.induct budget now with
  | case1 l h => rw [trim, ite_eq_left h]; exact .inl rfl
  | case2 l h e => rw [trim, ite_eq_right h]; split <;> simp_all
  | case3 l h p e ih =>
    rw [trim, ite_eq_right h]
    split
    · simp_all
    · rename_i q e'
      rw [e] at e'; cases e'
      have m := (oldest_some e).1
      rcases ih with same | ⟨q, hq, over⟩
      · have := total_erase m
        exact .inr ⟨p, m, by rw [same]; omega⟩
      · exact .inr ⟨q, List.mem_of_mem_erase hq, over⟩

end Budget

/-! ## 7. Blur

`blur_line` averages `2 r + 1` neighbours of every sample with a running sum. Samples are
integers here: the rounding of floating point is left out. -/
namespace Blur

def sumTo (f : Nat → Int) : Nat → Int
  | 0 => 0
  | n + 1 => sumTo f n + f n

/-- What a blur is: for each `i < n` the sum of the samples at most `r` away. -/
def window (s : Nat → Int) (n r i : Nat) : Int :=
  sumTo (fun j => if i ≤ j + r ∧ j ≤ i + r then s j else 0) n

/-- The running sum before sample `i`: one sample enters and one leaves at each step. -/
def acc (s : Nat → Int) (n r : Nat) : Nat → Int
  | 0 => sumTo s (min r n)
  | i + 1 => acc s n r i + (if i + r < n then s (i + r) else 0) - (if r ≤ i then s (i - r) else 0)
def out (s : Nat → Int) (n r i : Nat) : Int := acc s n r i + (if i + r < n then s (i + r) else 0)

theorem sum_congr {f g : Nat → Int} : ∀ {n}, (∀ j, j < n → f j = g j) → sumTo f n = sumTo g n
  | 0, _ => rfl
  | n + 1, h => by simp only [sumTo]; rw [sum_congr fun j hj => h j (by omega), h n (by omega)]
theorem sum_add (f g : Nat → Int) : ∀ n, sumTo (fun j => f j + g j) n = sumTo f n + sumTo g n
  | 0 => rfl
  | n + 1 => by simp only [sumTo, sum_add f g n]; omega
theorem sum_one (s : Nat → Int) (k : Nat) : ∀ n, sumTo (fun j => if j = k then s j else 0) n = if k < n then s k else 0
  | 0 => by simp [sumTo]
  | n + 1 => by
    simp only [sumTo, sum_one s k n]
    by_cases h : n = k
    · subst h; simp
    · by_cases h2 : k < n
      · simp [h, h2, show k < n + 1 by omega]
      · simp [h, h2, show ¬ k < n + 1 by omega]
theorem sum_cut (s : Nat → Int) (r : Nat) : ∀ n, sumTo (fun j => if j < r then s j else 0) n = sumTo s (min r n)
  | 0 => by simp [sumTo]
  | n + 1 => by
    simp only [sumTo, sum_cut s r n]
    by_cases h : n < r
    · rw [show min r n = n by omega, show min r (n + 1) = n + 1 by omega]; simp [sumTo, h]
    · rw [show min r n = r by omega, show min r (n + 1) = r by omega]; simp [h]

theorem acc_eq (s : Nat → Int) (n r : Nat) : ∀ i, i ≤ n →
    acc s n r i = sumTo (fun j => if i ≤ j + r ∧ j < i + r then s j else 0) n
  | 0, _ => by
    simp only [acc]; rw [← sum_cut]
    exact sum_congr fun j _ => by simp
  | i + 1, hi => by
    simp only [acc]; rw [acc_eq s n r i (by omega), ← sum_one s (i + r) n]
    have low : (if r ≤ i then s (i - r) else 0) = sumTo (fun j => if j + r = i then s j else 0) n := by
      by_cases h : r ≤ i
      · have := sum_one s (i - r) n
        rw [ite_eq_left (by omega)] at this
        rw [ite_eq_left h, ← this]
        exact sum_congr fun j _ => by simp only [show (j = i - r) = (j + r = i) from propext ⟨by omega, by omega⟩]
      · rw [ite_eq_right h, sum_congr (g := fun _ => 0) fun j _ => ite_eq_right (by omega)]
        have : ∀ n, sumTo (fun _ => 0) n = 0 := fun n => by induction n <;> simp_all [sumTo]
        rw [this]
    rw [low]
    have : ∀ a b c : Int, a + b = c + b - b + b → a = c := by intros; omega
    have key : sumTo (fun j => if i + 1 ≤ j + r ∧ j < i + 1 + r then s j else 0) n + sumTo (fun j => if j + r = i then s j else 0) n
        = sumTo (fun j => if i ≤ j + r ∧ j < i + r then s j else 0) n + sumTo (fun j => if j = i + r then s j else 0) n := by
      rw [← sum_add, ← sum_add]
      refine sum_congr fun j _ => ?_
      repeat' split
      all_goals omega
    omega

/-- **The running sum is the blur**: every output is exactly the sum over its window. -/
theorem same (s : Nat → Int) (n r i : Nat) (hi : i < n) : out s n r i = window s n r i := by
  unfold out window
  rw [acc_eq s n r i (by omega), ← sum_one s (i + r) n, ← sum_add]
  refine sum_congr fun j _ => ?_
  repeat' split
  all_goals omega

/-- Additions and subtractions made for `i` outputs. -/
def work (n r : Nat) : Nat → Nat
  | 0 => min r n
  | i + 1 => work n r i + (if i + r < n then 1 else 0) + (if r ≤ i then 1 else 0)

theorem work_eq (n r : Nat) : ∀ i, work n r i = min r n + min i (n - r) + (i - r)
  | 0 => by simp [work]
  | i + 1 => by
    simp only [work, work_eq n r i]
    repeat' split
    all_goals omega

/-- **The radius costs nothing**: a line of `n` samples takes at most `2 n` additions,
however wide the blur. Adding up each window takes about `(2 r + 1) n`. -/
theorem linear (n r : Nat) : work n r n ≤ 2 * n := by
  rw [work_eq]; omega

end Blur

/-! ## 8. Styling only what changed

The engine keeps the style of every element with the part of the parent's style it was made
from (`Memo`). A change to the document drops the styles it can reach. The next pass
(`Styler::style_element`) takes a kept style if that part is still the same.

`f p r` is the style of an element with the rules `r` in a parent styled `p`, and `part p`
is what a child can see of `p`. That the right styles are dropped is an assumption here
(`Sound`), not a result. -/
namespace Restyle
variable {R S P : Type} [DecidableEq P]

/-- An element: whether its kept style was dropped, its rules at the last pass and now. -/
inductive Tree (R : Type) where
  | node (hit : Bool) (was now : R) (kids : List (Tree R))
inductive Styled (S : Type) where
  | node (s : S) (kids : List (Styled S))

mutual
/-- Rules changed only where a style was dropped. -/
def Sound : Tree R → Prop
  | .node hit was now kids => (hit = false → was = now) ∧ Sounds kids
def Sounds : List (Tree R) → Prop
  | [] => True
  | t :: ts => Sound t ∧ Sounds ts
end

mutual
/-- Style everything from nothing. -/
def full (f : S → R → S) (p : S) : Tree R → Styled S
  | .node _ _ now kids => .node (f p now) (fulls f (f p now) kids)
def fulls (f : S → R → S) (p : S) : List (Tree R) → List (Styled S)
  | [] => []
  | t :: ts => full f p t :: fulls f p ts
end

/-- The style of one element: `o` and `p` are the parent's style at the last pass and now. -/
def one (f : S → R → S) (part : S → P) (o p : S) (hit : Bool) (was now : R) : S :=
  if hit = false ∧ part o = part p then f o was else f p now
/-- And how many styles had to be computed for it. -/
def cost (part : S → P) (o p : S) (hit : Bool) : Nat :=
  if hit = false ∧ part o = part p then 0 else 1

mutual
def quick (f : S → R → S) (part : S → P) (o p : S) : Tree R → Styled S
  | .node hit was now kids =>
    .node (one f part o p hit was now) (quicks f part (f o was) (one f part o p hit was now) kids)
def quicks (f : S → R → S) (part : S → P) (o p : S) : List (Tree R) → List (Styled S)
  | [] => []
  | t :: ts => quick f part o p t :: quicks f part o p ts
end
mutual
def work (f : S → R → S) (part : S → P) (o p : S) : Tree R → Nat
  | .node hit was now kids =>
    cost part o p hit + works f part (f o was) (one f part o p hit was now) kids
def works (f : S → R → S) (part : S → P) (o p : S) : List (Tree R) → Nat
  | [] => 0
  | t :: ts => work f part o p t + works f part o p ts
end

theorem one_eq {f : S → R → S} {part : S → P} (see : ∀ p q r, part p = part q → f p r = f q r)
    (o p hit) {was now : R} (h : hit = false → was = now) : one f part o p hit was now = f p now := by
  unfold one; split
  · rename_i c; rw [h c.1]; exact see _ _ _ c.2
  · rfl

mutual
/-- **Skipping changes nothing**: the result is that of styling the whole document again,
if a style depends on nothing but the rules and the visible part of the parent. -/
theorem same {f : S → R → S} {part : S → P} (see : ∀ p q r, part p = part q → f p r = f q r) :
    ∀ (t : Tree R) (o p : S), Sound t → quick f part o p t = full f p t
  | .node hit was now kids, o, p, h => by
    simp only [Sound] at h
    simp only [quick, full, one_eq see o p hit h.1, sames see kids _ _ h.2]
theorem sames {f : S → R → S} {part : S → P} (see : ∀ p q r, part p = part q → f p r = f q r) :
    ∀ (ts : List (Tree R)) (o p : S), Sounds ts → quicks f part o p ts = fulls f p ts
  | [], _, _, _ => rfl
  | t :: ts, o, p, h => by
    simp only [Sounds] at h
    simp only [quicks, fulls, same see t o p h.1, sames see ts o p h.2]
end

mutual
def size : Tree R → Nat
  | .node _ _ _ kids => 1 + sizes kids
def sizes : List (Tree R) → Nat
  | [] => 0
  | t :: ts => size t + sizes ts
end
mutual
/-- The elements whose style was dropped, with everything inside them. -/
def touched : Tree R → Nat
  | .node hit was now kids => if hit then size (.node hit was now kids) else toucheds kids
def toucheds : List (Tree R) → Nat
  | [] => 0
  | t :: ts => touched t + toucheds ts
end

mutual
theorem work_le_size (f : S → R → S) (part : S → P) : ∀ (t : Tree R) (o p : S), work f part o p t ≤ size t
  | .node hit was now kids, o, p => by
    have := works_le_sizes f part kids (f o was) (one f part o p hit was now)
    have : cost part o p hit ≤ 1 := by unfold cost; split <;> omega
    simp only [work, size]; omega
theorem works_le_sizes (f : S → R → S) (part : S → P) : ∀ (ts : List (Tree R)) (o p : S), works f part o p ts ≤ sizes ts
  | [], _, _ => by simp [works, sizes]
  | t :: ts, o, p => by
    have := work_le_size f part t o p
    have := works_le_sizes f part ts o p
    simp only [works, sizes]; omega
end

mutual
/-- **Only the changed places cost anything**: no more styles are computed than there are
elements at or inside the dropped ones, however large the rest of the document is. -/
theorem local_work (f : S → R → S) (part : S → P) :
    ∀ (t : Tree R) (o p : S), part o = part p → work f part o p t ≤ touched t
  | .node true was now kids, o, p, _ => by
    simp only [touched, ite_true]; exact work_le_size f part _ o p
  | .node false was now kids, o, p, h => by
    have := local_works f part kids (f o was) (f o was) rfl
    simp only [work, touched, cost, one, h, and_self, ite_true, Nat.zero_add]
    simpa using this
theorem local_works (f : S → R → S) (part : S → P) :
    ∀ (ts : List (Tree R)) (o p : S), part o = part p → works f part o p ts ≤ toucheds ts
  | [], _, _, _ => by simp [works, toucheds]
  | t :: ts, o, p, h => by
    have := local_work f part t o p h
    have := local_works f part ts o p h
    simp only [works, toucheds]; omega
end

/-- **A change stops where it stops showing**: if the new style of a dropped element looks
the same to its children, the ones that were not dropped themselves cost nothing. -/
theorem stops (f : S → R → S) (part : S → P) (o p : S) (was now : R) (kids : List (Tree R))
    (h : part (f o was) = part (f p now)) : work f part o p (.node true was now kids) ≤ 1 + toucheds kids := by
  have := local_works f part kids (f o was) (f p now) h
  simp only [work, cost, one]
  simpa using this

end Restyle

/-! ## 9. Sharing out the bands

In `raster::render` a thread that is done takes the next band. So a band always goes to the
thread with the least work so far. Times are whole numbers; starting threads and waiting for
memory are left out. -/
namespace Threads

/-- `Any m ts l`: bands taking the times `ts` were given to `m` threads somehow, and `l` is
how long each of them works. -/
inductive Any (m : Nat) : List Nat → List Nat → Prop
  | start : Any m [] (List.replicate m 0)
  | give {ts a x b} (t) : Any m ts (a ++ x :: b) → Any m (t :: ts) (a ++ (x + t) :: b)

/-- The same, with each band given to a thread that is free first. -/
inductive Greedy (m : Nat) : List Nat → List Nat → Prop
  | start : Greedy m [] (List.replicate m 0)
  | give {ts a x b} (t) : Greedy m ts (a ++ x :: b) → (∀ y ∈ a ++ x :: b, x ≤ y) →
      Greedy m (t :: ts) (a ++ (x + t) :: b)

theorem any_sum {m ts l} (h : Any m ts l) : l.length = m ∧ l.sum = ts.sum := by
  induction h with
  | start => simp
  | give t _ ih => simp at *; omega
theorem greedy_sum {m ts l} (h : Greedy m ts l) : l.length = m ∧ l.sum = ts.sum := by
  induction h with
  | start => simp
  | give t _ _ ih => simp at *; omega

theorem least {x : Nat} : ∀ {l : List Nat}, (∀ y ∈ l, x ≤ y) → l.length * x ≤ l.sum
  | [], _ => by simp
  | y :: l, h => by
    have := least (l := l) fun z hz => h z (by simp [hz])
    have := h y (by simp)
    simp only [List.length_cons, List.sum_cons, Nat.add_mul, Nat.one_mul]; omega
theorem most {T : Nat} : ∀ {l : List Nat}, (∀ y ∈ l, y ≤ T) → l.sum ≤ l.length * T
  | [], _ => by simp
  | y :: l, h => by
    have := most (l := l) fun z hz => h z (by simp [hz])
    have := h y (by simp)
    simp only [List.length_cons, List.sum_cons, Nat.add_mul, Nat.one_mul]; omega

/-- **Evenly shared**: no thread works longer than an even share and one band, less that
band's own share. (All times `m`, the number of threads; `g` is the time of the slowest band.) -/
theorem even {m ts l g} (hm : 0 < m) (h : Greedy m ts l) (slow : ∀ t ∈ ts, t ≤ g) :
    ∀ x ∈ l, m * x + g ≤ ts.sum + m * g := by
  induction h with
  | start =>
    intro x hx
    have := List.eq_of_mem_replicate hx
    subst this
    have : 1 * g ≤ m * g := Nat.mul_le_mul_right g (by omega)
    simp; omega
  | @give ts a x b t run low ih =>
    have ih := ih fun s hs => slow s (by simp [hs])
    have ⟨len, sum⟩ := greedy_sum run
    have tg := slow t (by simp)
    have hx : m * x ≤ ts.sum := by rw [← len, ← sum]; exact least low
    intro y hy
    simp only [List.sum_cons]
    simp only [List.mem_append, List.mem_cons] at hy
    rcases hy with hy | rfl | hy
    · have := ih y (by simp [hy]); omega
    · obtain ⟨k, rfl⟩ : ∃ k, m = k + 1 := ⟨m - 1, by omega⟩
      have : k * t ≤ k * g := Nat.mul_le_mul_left k tg
      simp only [Nat.mul_add, Nat.add_mul, Nat.one_mul] at *; omega
    · have := ih y (by simp [hy]); omega

theorem holds {m ts l} (h : Any m ts l) : ∀ t ∈ ts, ∃ y ∈ l, t ≤ y := by
  induction h with
  | start => simp
  | @give ts a x b t _ ih =>
    intro s hs
    rcases List.mem_cons.mp hs with rfl | hs
    · exact ⟨x + s, by simp, by omega⟩
    · obtain ⟨y, hy, le⟩ := ih s hs
      simp only [List.mem_append, List.mem_cons] at hy
      rcases hy with hy | rfl | hy
      · exact ⟨y, by simp [hy], le⟩
      · exact ⟨y + t, by simp, by omega⟩
      · exact ⟨y, by simp [hy], le⟩

/-- **Never worse than twice the best**: if there is any way at all to share out the bands
that is done by time `T`, taking the next free one is done by `2 T`. No times have to be
known beforehand. -/
theorem twice {m ts l l' T} (h : Greedy m ts l) (best : Any m ts l') (done : ∀ y ∈ l', y ≤ T) :
    ∀ x ∈ l, x ≤ 2 * T := by
  intro x hx
  have hm : 0 < m := by rw [← (greedy_sum h).1]; exact List.length_pos_of_mem hx
  have slow : ∀ t ∈ ts, t ≤ T := fun t ht => by
    obtain ⟨y, hy, le⟩ := holds best t ht
    have := done y hy; omega
  have e := even hm h slow x hx
  have ⟨len, sum⟩ := any_sum best
  have s := most done
  rw [len, sum] at s
  have : m * x ≤ m * (2 * T) := by
    rw [show m * (2 * T) = m * T + m * T by rw [Nat.two_mul, Nat.mul_add]]; omega
  exact Nat.le_of_mul_le_mul_left this hm

end Threads

#print axioms Lines.fewest
#print axioms Lines.valid
#print axioms Lines.must_read
#print axioms Lines.must_remember
#print axioms Margins.collapse_spec
#print axioms Margins.strut_eq
#print axioms Bands.one_owner
#print axioms Sharing.same
#print axioms Sharing.fewest
#print axioms Caches.ceiling
#print axioms Caches.rare
#print axioms Budget.keeps
#print axioms Budget.ceiling
#print axioms Budget.oldest_first
#print axioms Budget.lazy
#print axioms Blur.same
#print axioms Blur.linear
#print axioms Restyle.same
#print axioms Restyle.local_work
#print axioms Restyle.stops
#print axioms Threads.even
#print axioms Threads.twice
