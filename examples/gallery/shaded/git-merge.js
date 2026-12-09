function draw(t) {
  clear("#172137");
  rect(-5,-5,330,190,{linear:[0,0,0,1],stops:["#263449","#19273b","#0e192b"]});
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
  const p = clamp(t, 0, 20);
  const main = "#ffc36b", feature = "#72d6ff", merge = "#ff7aa8", muted = "#52627d";
  rect(18, 18, 284, 144, shade("#354a65","#263650","#172740"));
  text(30, 34, "git branches", 13, "#fff");
  text(30, 65, "main", 10, main);
  text(30, 125, "feature", 10, feature);
  line(45, 70, 270, 70, muted, 3);
  line(125, 70, 170, 120, feature, 3);
  line(170, 120, 220, 120, feature, 3);
  line(220, 120, 270, 70, feature, 3);
  const commits = [
    [65, 70, 1, main, "A"], [105, 70, 2, main, "B"],
    [170, 120, 6, feature, "F1"], [220, 120, 8, feature, "F2"],
    [145, 70, 10, main, "C"], [270, 70, 14, merge, "M"]
  ];
  for (const [x, y, at, c, label] of commits) {
    if (p >= at) {
      const paint=c===main?shade("#ffe7a3",c,"#a36c63","round"):c===feature?shade("#c4ede2",c,"#4c7896","round"):shade("#ffe2c0",c,"#9a6079","round");
      circle(x+1,y+2,10,"#142238");circle(x,y,9,paint);
      circle(x, y, 4, "#172137");
      text(x, y - 15, label, 9, c, "center");
    }
  }
  if (p >= 4) text(125, 151, "branch", 9, feature, "center");
  if (p >= 10) text(145, 86, "main continues", 9, main, "center");
  if (p >= 14) text(270, 50, "merge", 9, merge, "center");
  text(30, 171, p < 14 ? "developing..." : "feature merged into main", 9, "#d6def0");
}
