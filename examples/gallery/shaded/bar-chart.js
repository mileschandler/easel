function draw(t) {
  clear("#172137");
  rect(-5,-5,330,190,{linear:[0,0,0,1],stops:["#263449","#19273b","#0e192b"]});
  rect(18,14,284,152,shade("#415670","#293b54","#19283e"));
  text(160,29,"Monthly signups",14,"#fff","center");
  for (const y of [57,79,101,123]) line(38,y,287,y,"#3b4d60",1);
  line(34,145,292,145,"#a9b9d6",1);
  line(34,42,34,145,"#a9b9d6",1);
  const months = ["Jan","Feb","Mar","Apr","May","Jun"];
  const values = [120,180,150,260,310,400];
  const max = 400, base = 145, scale = 0.22;
  for (let i = 0; i < 6; i++) {
    const p = Math.max(0, Math.min(1, (t - i * 1.2) / 1.2));
    const h = values[i] * scale * p;
    const x = 43 + i * 41;
    rect(x,base-h,30,h,shade("#ffe99c","#e8a25f","#9d5660"));
    if (h>3) {
      poly([[x,base-h+1],[x+3,base-h-2],[x+32,base-h-2],[x+29,base-h+1]],"#ffe29a");
      poly([[x+29,base-h+1],[x+32,base-h-2],[x+32,base-2],[x+29,base]],"#a16b62");
    }
    text(x+15,base-h-7,String(Math.round(values[i]*p)),9,"#fff","center");
    text(x+15,158,months[i],9,"#c9d5ed","center");
  }
  text(29,47,"400",8,"#a9b9d6","right");
  text(29,101,"200",8,"#a9b9d6","right");
}
