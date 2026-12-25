/-
Models of four algorithms used by Plume, with proofs. Needs only Lean 4 itself:

    lean proofs/Plume.lean

What is proved is a property of the *models* below. That the Rust code behaves like
the models is checked by random tests (crates/plume/tests/model.rs), not proved.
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

#print axioms Lines.fewest
#print axioms Lines.valid
#print axioms Lines.must_read
#print axioms Lines.must_remember
#print axioms Margins.collapse_spec
#print axioms Margins.strut_eq
#print axioms Bands.one_owner
